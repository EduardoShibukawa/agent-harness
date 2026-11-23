"""Standalone Collections Copilot (`POST /chat`), Customer 360 API, and Web UI (`copilot` module)."""

from __future__ import annotations

import json
import logging
import math
import re
import time
from contextlib import asynccontextmanager
from datetime import date
from pathlib import Path
from typing import Annotated, Any, Literal
from urllib.parse import urlsplit

from fastapi import FastAPI, Header, HTTPException, Query, Request
from fastapi.exceptions import RequestValidationError
from fastapi.responses import HTMLResponse, JSONResponse, RedirectResponse, Response
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, ConfigDict, Field, field_validator, model_validator
from starlette.middleware.trustedhost import TrustedHostMiddleware
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from altpay import (
    AltPayClient,
    AltPayEngine,
    ToolboxUnavailableError,
    create_altpay_router,
    internal_token,
    is_ui_route,
)
from common.errors import DomainError
from common.tracing import (
    SERVICE_CHAT,
    name_server_span,
    sampled_trace_id,
    server_span,
    service_name,
    set_span_attributes,
    strip_trace_context,
)
from common.utc import parse_utc_iso
from common.types import TenantScope, as_tenant_scope
from src.config import Settings, settings
from src.copilot.agent import CollectionsAgent
from src.copilot.llm_client import RemoteLLMError
from common.limits import (
    CONVERSATION_ID_RE,
    HISTORY_MAX_LIMIT,
    MAX_BODY_BYTES,
    MAX_MESSAGE_CHARS,
    SQLITE_MAX_INT,
)
from src.copilot.security.rate_limit import TokenBucketRateLimiter
from src.copilot.store import CopilotStore
from src.copilot.store.text import normalize_conversation_title
from src.knowledge.playbook_kb import PlaybookKB
from src.knowledge.retriever import HybridRetriever
from src.observability import (
    configure_logging,
    get_logger,
    log_event,
    metrics,
    new_request_id,
    observability_scope,
)
from src.receivables.repository import ReceivablesRepository

_logger = get_logger("http")

CUSTOMER_ID_RE = re.compile(r"^cus_[a-z0-9]+$", re.IGNORECASE)


# Message/body limits and the conversation id pattern are shared cross-layer limits
# (common/limits.py). Request bodies above MAX_BODY_BYTES are refused with 413 before parsing.
MAX_SIMULATED_MODEL_SECONDS = 600.0
REQUEST_ID_RE = re.compile(r"^[A-Za-z0-9._:-]{1,64}$")

# `/api/client-events` (plan §7.2): a bounded, label-fixed browser telemetry sink. Its own per-IP token
# bucket (30/min, burst 10) is separate from the tenant limiter, bodies are capped at 8 KB, `message` and
# `stack` are truncated server-side, and only fixed-cardinality labels reach the counter — never ids,
# messages, or a customer id. No budget is spent, and no customer data is attached.
CLIENT_EVENT_MAX_BODY_BYTES = 8 * 1024
CLIENT_EVENT_MAX_MESSAGE_CHARS = 500
CLIENT_EVENT_MAX_STACK_CHARS = 4096
CLIENT_EVENT_RPM = 30
CLIENT_EVENT_BURST = 10
CLIENT_EVENT_ROUTE_PATTERN = r"^[a-z][a-z0-9_-]{0,63}$"
CLIENT_EVENT_TRACE_ID_PATTERN = r"^[0-9a-fA-F]{32}$"
# The route templates a browser error may name; anything else is recorded under "other" (bounded labels).
CLIENT_EVENT_ROUTE_ALLOWLIST = frozenset(
    {"overview", "invoices", "contacts", "payouts", "activity", "approvals", "home", "recent", "chat"}
)

# Deep links `/ui/switch?next=` may redirect to. These are the same-origin route templates the legacy
# router understands (`src/copilot/ui/js/router.js`); anything else falls back to `/` — no open redirect.
_SWITCH_PATH_RE = re.compile(
    r"^(?:/|/conversations|/c/[A-Za-z0-9_.-]{1,128}"
    r"|/c/[A-Za-z0-9_.-]{1,128}/(?:overview|invoices|contacts|payouts|activity|approvals|chat)"
    r"|/c/[A-Za-z0-9_.-]{1,128}/chat/[A-Za-z0-9_.:-]{1,128})$"
)
_SWITCH_QUERY_RE = re.compile(r"^[^=&?#\s]+=[^=&?#\s]*(?:&[^=&?#\s]+=[^=&?#\s]*)*$")
_SWITCH_MAX_NEXT_CHARS = 256


def _safe_switch_target(raw: str | None) -> str:
    """A router-known, same-origin deep link, or `/` when `raw` is absent/unsafe (no open redirect)."""
    if not raw or len(raw) > _SWITCH_MAX_NEXT_CHARS:
        return "/"
    # `\` is treated as `/` by browsers and `%` could hide an encoded slash/backslash; neither is allowed.
    if "\\" in raw or "%" in raw or any(ch.isspace() or ord(ch) < 0x20 or ord(ch) == 0x7F for ch in raw):
        return "/"
    try:
        parts = urlsplit(raw)
    except ValueError:
        return "/"
    # Exactly one leading `/`: no scheme, no authority (`//evil.com`, `https://evil.com`), no fragment.
    if parts.scheme or parts.netloc or parts.fragment or not parts.path.startswith("/") or raw.startswith("//"):
        return "/"
    if not _SWITCH_PATH_RE.match(parts.path):
        return "/"
    if parts.query and not _SWITCH_QUERY_RE.match(parts.query):
        return "/"
    return raw


SECURITY_HEADERS = {
    "X-Content-Type-Options": "nosniff",
    "X-Frame-Options": "DENY",
    "Referrer-Policy": "no-referrer",
    "Content-Security-Policy": (
        "default-src 'self'; "
        "script-src 'self'; "
        "style-src 'self' 'unsafe-inline'; "
        "font-src 'self'; "
        "img-src 'self' data:; connect-src 'self'; "
        "frame-ancestors 'none'; base-uri 'none'; form-action 'self'"
    ),
}


class BodySizeLimitMiddleware:
    """Refuse bodies over `max_bytes` with 413 before any parsing (Content-Length or streamed).

    `path_limits` overrides the cap per exact request path (e.g. the 8 KB `/api/client-events` body,
    tighter than the 64 KB chat body).
    """

    def __init__(
        self,
        app: ASGIApp,
        max_bytes: int = MAX_BODY_BYTES,
        *,
        path_limits: dict[str, int] | None = None,
    ) -> None:
        self.app = app
        self.max_bytes = max_bytes
        self.path_limits = dict(path_limits or {})

    async def _reject(self, send: Send) -> None:
        body = b'{"detail":"Request body too large."}'
        await send(
            {
                "type": "http.response.start",
                "status": 413,
                "headers": [(b"content-type", b"application/json"), (b"content-length", str(len(body)).encode())],
            }
        )
        await send({"type": "http.response.body", "body": body})

    async def __call__(self, scope: Scope, receive: Receive, send: Send) -> None:
        if scope["type"] != "http":
            await self.app(scope, receive, send)
            return
        limit = self.path_limits.get(scope.get("path") or "", self.max_bytes)
        declared = dict(scope.get("headers") or []).get(b"content-length")
        if declared is not None:
            try:
                too_big = int(declared) > limit
            except ValueError:
                too_big = True
            if too_big:
                await self._reject(send)
                return
        # Buffer (bounded) so a chunked body without Content-Length is limited too.
        chunks: list[bytes] = []
        size = 0
        more = True
        while more:
            message = await receive()
            if message["type"] != "http.request":
                break
            chunk = message.get("body", b"")
            size += len(chunk)
            if size > limit:
                await self._reject(send)
                return
            chunks.append(chunk)
            more = message.get("more_body", False)
        buffered = b"".join(chunks)
        replayed = False

        async def replay() -> Message:
            nonlocal replayed
            if not replayed:
                replayed = True
                return {"type": "http.request", "body": buffered, "more_body": False}
            return await receive()

        await self.app(scope, replay, send)


class ChatRequest(BaseModel):
    message: str = Field(max_length=MAX_MESSAGE_CHARS)
    conversation_id: str | None = None
    approval_id: str | None = Field(default=None, min_length=1, max_length=128)
    require_approval_target: bool = False
    invoice_number: str | None = Field(default=None, min_length=1, max_length=64)
    origin_tab: Literal["overview", "invoices", "contacts", "payouts", "activity", "approvals"] | None = None
    # The browser's id for one turn; a retry after a lost response sends the same id and gets the
    # stored answer instead of a second run (JUDGE-A-retry).
    client_request_id: str | None = Field(default=None, pattern=r"^[A-Za-z0-9_-]{8,64}$")

    @field_validator("message")
    @classmethod
    def _non_blank(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            raise ValueError("message must not be empty")
        return stripped


class ClientEventRequest(BaseModel):
    """A browser-originated error/telemetry event (`POST /api/client-events`, plan §7.2).

    Strict where it matters — `type` and `ui_impl` are fixed enums, `route` is a plain route template,
    and the ids are regex-validated — and lenient on length, where `message`/`stack` are truncated
    server-side rather than rejected. Extra fields are forbidden; nothing is ever echoed back.
    """

    model_config = ConfigDict(extra="forbid")

    type: Literal["error", "vital"]
    message: str = Field(min_length=1)
    stack: str | None = None
    route: str | None = Field(default=None, pattern=CLIENT_EVENT_ROUTE_PATTERN)
    ui_impl: Literal["legacy", "web"]
    request_id: str | None = Field(default=None, pattern=REQUEST_ID_RE.pattern)
    trace_id: str | None = Field(default=None, pattern=CLIENT_EVENT_TRACE_ID_PATTERN)

    @field_validator("message")
    @classmethod
    def _non_blank(cls, value: str) -> str:
        stripped = value.strip()
        if not stripped:
            raise ValueError("message must not be empty")
        return stripped


# History read model query bounds (shared cross-layer limits, common/limits.py).
HistoryLimit = Annotated[int, Query(ge=1, le=HISTORY_MAX_LIMIT)]
HistoryOffset = Annotated[int, Query(ge=0, le=SQLITE_MAX_INT)]
HistoryBefore = Annotated[int | None, Query(ge=1, le=SQLITE_MAX_INT)]
HistorySearch = Annotated[str, Query(max_length=160)]
ApprovalStateFilter = Annotated[Literal["open", "failed", "recent"], Query()]


class ConversationMetaPatch(BaseModel):
    model_config = ConfigDict(extra="forbid", strict=True)
    title: str | None = None
    archived: bool | None = None

    @field_validator("title")
    @classmethod
    def validate_title(cls, value: str | None) -> str:
        if value is None:
            raise ValueError("Title must be text without control characters.")
        return normalize_conversation_title(value)

    @field_validator("archived")
    @classmethod
    def validate_archived(cls, value: bool | None) -> bool:
        if value is None:
            raise ValueError("Archived must be true or false.")
        return value

    @model_validator(mode="after")
    def validate_patch(self) -> ConversationMetaPatch:
        if not self.model_fields_set:
            raise ValueError("Provide title, archived, or both.")
        return self


def data_refresh_status(medallion_dir: Path) -> dict[str, Any]:
    """The last refresh as the ETL recorded it beside gold/ (ARCH-46). A refused refresh carries `notice`, the
    one line the workspace shows while the previous data keeps serving; no file means no refresh was refused."""
    try:
        status = json.loads((medallion_dir / "refresh_status.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {"state": "ok", "notice": None}
    return {
        "state": str(status.get("state") or "ok"),
        "notice": status.get("notice") if status.get("state") == "refused" else None,
        "refused_at_utc": status.get("refused_at_utc"),
        "serving_built_at_utc": status.get("serving_built_at_utc"),
        "problems": status.get("problems") or [],
    }


def create_copilot_app(
    app_settings: Settings | None = None,
    *,
    altpay_client: AltPayClient | None = None,
    force_reset_oltp: bool = False,
    eager_init: bool = True,
) -> FastAPI:
    """Create the Collections Copilot + UI FastAPI application.

    Runs either in-process (when `altpay_base_url` is unset and no `altpay_client` is injected)
    or decoupled over HTTP against a standalone `toolbox` (`altpay`) service.
    """
    cfg = app_settings or settings
    configure_logging(level=cfg.log_level, log_format=cfg.log_format)
    store = ReceivablesRepository(cfg)

    db: Any = None
    raw_engine: AltPayEngine | None = None
    if altpay_client is not None:
        client = altpay_client
        raw_engine = client.engine
    elif cfg.altpay_base_url:
        client = AltPayClient(base_url=cfg.altpay_base_url)
    else:
        raw_engine = AltPayEngine(cfg, store=store)
        db = raw_engine.db
        client = AltPayClient(engine=raw_engine)

    kb = PlaybookKB(cfg)
    # The copilot's own state lives in its own file in both modes (ARCH-10); AltPay never sees it.
    copilot_store = CopilotStore(cfg)
    agent = CollectionsAgent(app_settings=cfg, store=store, engine=client, kb=kb, copilot_store=copilot_store)
    retriever = HybridRetriever(store, client, kb)
    limiter = TokenBucketRateLimiter(requests_per_minute=cfg.rate_limit_rpm)
    # Global per-IP bucket checked before header validation, so switching X-Customer-Id cannot
    # reset the limit. Defaults to 4x the per-customer rate.
    ip_limiter = TokenBucketRateLimiter(requests_per_minute=cfg.rate_limit_ip_rpm or cfg.rate_limit_rpm * 4)
    # `/api/client-events` has its own per-IP bucket, separate from the tenant limiter (plan §7.2).
    client_events_limiter = TokenBucketRateLimiter(
        requests_per_minute=CLIENT_EVENT_RPM, burst_capacity=CLIENT_EVENT_BURST
    )

    @asynccontextmanager
    async def lifespan(_app: FastAPI):
        store.ensure_loaded()
        if raw_engine is not None:
            raw_engine.initialize(force_reset=force_reset_oltp)
        copilot_store.initialize(force_reset=force_reset_oltp)
        kb.load()
        try:
            yield
        finally:
            client.close()

    app = FastAPI(
        title="Quellbrook Collections Assistant & Fake AltPay API",
        version="0.1.0",
        lifespan=lifespan,
    )
    app.state.settings = cfg
    app.state.receivables_repository = store
    app.state.oltp_db = db
    app.state.altpay_engine = raw_engine
    app.state.altpay_client = client
    app.state.copilot_store = copilot_store
    app.state.playbook_kb = kb
    app.state.collections_agent = agent
    app.state.hybrid_retriever = retriever
    app.state.rate_limiter = limiter
    app.state.ip_rate_limiter = ip_limiter
    app.state.client_events_limiter = client_events_limiter

    @app.exception_handler(ToolboxUnavailableError)
    async def toolbox_unavailable(_: Request, err: ToolboxUnavailableError) -> JSONResponse:
        return JSONResponse(
            status_code=503, content={"detail": err.detail}, headers={"Retry-After": str(err.retry_after_seconds)}
        )

    @app.exception_handler(RequestValidationError)
    async def validation_error_handler(_request: Request, exc: RequestValidationError) -> JSONResponse:
        # Never echo the submitted input back (a huge or hostile body would be reflected).
        detail = [
            {"loc": list(e.get("loc", ())), "msg": e.get("msg", ""), "type": e.get("type", "")} for e in exc.errors()
        ]
        return JSONResponse(status_code=422, content={"detail": detail})

    trace_service = service_name(SERVICE_CHAT)

    def _is_browser_route(request: Request) -> bool:
        """Routes the browser itself calls directly: their inbound trace context is never trusted."""
        path = request.url.path
        if path == "/chat" or path.startswith("/api/"):
            return True
        if path.startswith("/altpay/"):
            return is_ui_route(request.method, path[len("/altpay/") :])
        return False

    @app.middleware("http")
    async def observability_middleware(request: Request, call_next: Any) -> Any:
        presented_rid = (request.headers.get("X-Request-Id") or "").strip()
        rid = presented_rid if REQUEST_ID_RE.match(presented_rid) else new_request_id()
        hdr_cid = (request.headers.get("X-Customer-Id") or "").strip() or None
        # Browser-origin requests carry traceparent/tracestate/baggage that must not be trusted: strip
        # them so the server span is a fresh root (plan §7.1). chat -> toolbox propagation is untouched.
        span_headers = strip_trace_context(request.headers) if _is_browser_route(request) else request.headers
        t0 = time.perf_counter()
        with (
            observability_scope(request_id=rid, customer_id=hdr_cid),
            server_span(trace_service, request.method, request.url.path, span_headers) as span,
        ):
            response = await call_next(request)
            elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
            response.headers["X-Request-Id"] = rid
            trace_id = sampled_trace_id(span)
            if trace_id:
                response.headers["X-Trace-Id"] = trace_id
            for name, value in SECURITY_HEADERS.items():
                response.headers.setdefault(name, value)
            if (
                request.url.path.startswith("/ui/")
                or request.url.path.startswith("/web/")
                or "text/html" in response.headers.get("content-type", "")
            ):
                # The UI's ES modules and pages are revalidated on every load (a cheap 304 by ETag), so an
                # update never leaves a browser running a stale router.js against a new server.
                response.headers.setdefault("Cache-Control", "no-cache")
            # Label by route template (bounded cardinality), never the raw path.
            route = request.scope.get("route")
            path_label = getattr(route, "path", None)
            if path_label is None:
                # Mounted static assets are served by the StaticFiles app, which does not set
                # `scope["route"]`; bucket them under one fixed label so browser asset fetches
                # are counted without unbounded per-file cardinality.
                path_label = "static" if isinstance(request.scope.get("endpoint"), StaticFiles) else "unmatched"
            name_server_span(span, request.method, getattr(route, "path", None), response.status_code)
            # Liveness/metrics probes and unmatched 404s never pollute the request counters.
            quiet = path_label in {"/health", "/metrics"} or (path_label == "unmatched" and response.status_code == 404)
            if not quiet:
                metrics.inc(
                    "http_requests_total", method=request.method, path=path_label, status=str(response.status_code)
                )
                metrics.observe_ms("http_request_ms", elapsed_ms)
            lvl = logging.DEBUG if request.url.path in {"/health", "/metrics", "/"} else logging.INFO
            log_event(
                _logger,
                lvl,
                "http_request_completed",
                method=request.method,
                path=path_label,
                status_code=response.status_code,
                elapsed_ms=elapsed_ms,
            )
            return response

    if eager_init:
        store.ensure_loaded()
        if raw_engine is not None:
            raw_engine.initialize(force_reset=force_reset_oltp)
        copilot_store.initialize(force_reset=force_reset_oltp)
        kb.load()

    # Outermost last: refuse bad Host headers, then oversized bodies, before any route runs.
    app.add_middleware(
        BodySizeLimitMiddleware,
        max_bytes=MAX_BODY_BYTES,
        path_limits={"/api/client-events": CLIENT_EVENT_MAX_BODY_BYTES},
    )
    app.add_middleware(TrustedHostMiddleware, allowed_hosts=list(cfg.allowed_hosts))

    if raw_engine is not None:
        # In-process (`make run`): the collector UI routes stay open to the browser; every other write
        # needs ALTPAY_INTERNAL_TOKEN when it is set.
        app.include_router(
            create_altpay_router(internal_token=internal_token(), guard_writes=True, ui_routes_open=True)
        )
    else:

        @app.api_route(
            "/altpay/{subpath:path}",
            methods=["GET", "POST", "PUT", "DELETE", "PATCH"],
        )
        async def proxy_altpay(subpath: str, request: Request) -> JSONResponse:
            # The proxy carries the internal token, so it relays only the collector UI's own routes.
            if not is_ui_route(request.method, subpath):
                return JSONResponse(status_code=403, content={"detail": "Not a collector UI AltPay endpoint."})
            raw_body = await request.body()
            json_body: Any = None
            if raw_body:
                try:
                    json_body = await request.json()
                except Exception:
                    json_body = None
            status_code, payload = client.forward_http(
                request.method,
                f"/altpay/{subpath}",
                params=dict(request.query_params),
                json=json_body,
            )
            return JSONResponse(status_code=status_code, content=payload)

    @app.get("/health")
    def health() -> dict[str, Any]:
        try:
            budget: dict[str, Any] | None = client.get_budget()
            clock: dict[str, Any] | None = client.get_clock()
        except ToolboxUnavailableError:
            # The chat service is up but cannot reach AltPay: say so instead of failing the probe with a 500.
            budget = clock = None
        return {
            "status": "ok" if budget is not None else "degraded",
            "altpay_reachable": budget is not None,
            "service": "chat",
            "altpay_mode": "remote" if client.is_remote else "in_process",
            "active_customers": len(store.list_customers()),
            "current_utc": clock["current_utc"] if clock else None,
            "budget_remaining_cents": budget["remaining_cents"] if budget else None,
            "llm_mode": cfg.llm_mode,
            "llm_model": cfg.llm_model,
            "llm_configured": bool(cfg.llm_api_key),
            "jev_mode": cfg.jev_mode,
            "jev_model": cfg.jev_model,
            "jev_enabled": cfg.jev_mode == "auto" and bool(cfg.jev_api_key) and bool(cfg.jev_base_url),
            "langfuse_configured": bool(cfg.langfuse_public_key and cfg.langfuse_secret_key),
            "okf_chunks_loaded": len(kb.chunks),
            "data_refresh": data_refresh_status(Path(cfg.medallion_dir)),
        }

    @app.get("/metrics")
    def get_metrics() -> dict[str, Any]:
        return metrics.snapshot()

    @app.post("/api/client-events", status_code=204)
    def client_events(payload: ClientEventRequest, request: Request) -> Response:
        """Bounded browser telemetry inline (plan §7.2): zero budget cost, no customer data, no echo."""
        client_ip = request.client.host if request.client else "127.0.0.1"
        allowed, retry_after = client_events_limiter.consume((client_ip, "client-events"))
        if not allowed:
            return JSONResponse(
                status_code=429,
                content={"detail": "Too many client events. Please retry later."},
                headers={"Retry-After": str(retry_after)},
            )
        # Truncate server-side, then record only fixed-cardinality labels (never ids, messages or a customer id).
        message = payload.message[:CLIENT_EVENT_MAX_MESSAGE_CHARS]
        stack = (payload.stack or "")[:CLIENT_EVENT_MAX_STACK_CHARS] or None
        route = payload.route if payload.route in CLIENT_EVENT_ROUTE_ALLOWLIST else "other"
        log_event(
            _logger,
            logging.INFO,
            "client_event",
            source="browser",
            type=payload.type,
            ui_impl=payload.ui_impl,
            route=route,
            message=message,
            stack=stack,
            request_id=payload.request_id,
            trace_id=payload.trace_id,
        )
        metrics.inc("client_events_total", type=payload.type, ui_impl=payload.ui_impl, route=route)
        return Response(status_code=204)

    def _effective_ui_impl(request: Request) -> str:
        """The UI the `/` route serves: the `qb_ui` cookie when valid, else the `UI_IMPL` default."""
        cookie = (request.cookies.get("qb_ui") or "").strip().lower()
        if cookie in {"legacy", "web"}:
            return cookie
        return cfg.ui_impl

    @app.get("/ui/switch")
    def ui_switch(
        to: str = Query(..., min_length=1, max_length=16),
        next: str | None = Query(default=None),
    ) -> RedirectResponse:
        """Set the `qb_ui` cookie (allowlisted values only), then 303 to a validated same-origin path.

        `next` is never taken at face value: `_safe_switch_target` allows only router-known, same-origin
        deep links and otherwise falls back to `/`, so this endpoint cannot be used as an open redirect.
        """
        impl = to.strip().lower()
        if impl not in {"legacy", "web"}:
            raise HTTPException(status_code=422, detail="Unknown UI implementation.")
        target = _safe_switch_target(next)
        response = RedirectResponse(target, status_code=303)
        response.set_cookie("qb_ui", impl, httponly=True, samesite="lax", path="/")
        return response

    @app.get("/", response_class=HTMLResponse)
    @app.get("/conversations", response_class=HTMLResponse, include_in_schema=False)
    @app.get("/c/{customer_id}", response_class=HTMLResponse, include_in_schema=False)
    @app.get("/c/{customer_id}/{tab}", response_class=HTMLResponse, include_in_schema=False)
    def serve_ui(request: Request) -> HTMLResponse:
        if _effective_ui_impl(request) == "web":
            web_index = cfg.web_dist_dir / "index.html"
            if web_index.is_file():
                return HTMLResponse(web_index.read_text(encoding="utf-8"))
            # Web selected but its build is missing: serve the legacy UI rather than a blank screen.
        ui_path = cfg.ui_dir / "index.html"
        if not ui_path.exists():
            return HTMLResponse("<h1>Collector UI not built yet.</h1>", status_code=200)
        return HTMLResponse(ui_path.read_text(encoding="utf-8"))

    @app.get("/c/{customer_id}/chat/{conversation_id:path}", response_class=HTMLResponse, include_in_schema=False)
    def serve_chat_ui(conversation_id: str, request: Request) -> HTMLResponse:
        require_recoverable_id(conversation_id)
        return serve_ui(request)

    if cfg.ui_dir.is_dir():
        app.mount("/ui", StaticFiles(directory=cfg.ui_dir), name="ui")
    if cfg.web_dist_dir.is_dir():
        app.mount("/web", StaticFiles(directory=cfg.web_dist_dir), name="web_dist")

    @app.get("/api/ops/summary")
    def ops_summary() -> dict[str, Any]:
        """Read-only unit-economics snapshot (Wave 4.2C); every monetary value is integer cents.

        All figures are derived from the existing ledgers/gold — nothing is written, and no customer
        balance or raw message text is exposed. Formulas:

        * ``days_elapsed = clamp((current_utc.date - week_start.date).days + 1, 1, 7)`` — the AltPay
          budget week is Monday..Sunday (7 days), inclusive of today.
        * ``week_run_rate_cents = round(spent_cents / days_elapsed)`` — average spend per elapsed day.
        * ``projected_spend_cents = week_run_rate_cents * 7`` — this week's spend extrapolated to Sunday.
        * ``spend_by_mechanism`` — from the budget ledger: spend + entry count per named mechanism.
        * ``collected_cents = sum(runtime_invoice_payments amounts)`` — cash collected this period.
        * ``cost_per_dollar_collected_cents = round(spent_cents * 100 / collected_cents)`` when a
          dollar amount was collected, else 0: cents of cost per $1.00 collected.
        * Model cost and assistant-turn counts come from the copilot's persisted conversation ledger:
          ``model_cost_per_turn_cents = round(model_cost_cents / assistant_turns)`` else 0.
        * Turn routing comes from the in-memory ``chat_turns_total`` counter. A turn is deterministic
          unless its ``llm_provider`` starts with ``remote:``; ``deterministic_turn_pct`` is the share
          of successful turns answered without a live model (rounded to one decimal).
        * ``approval_rate_bps = round(10000 * consumed / (consumed + rejected))`` else 0 — the share
          of human-decided drafts the collector approved, in basis points.
        * ``customers_at_two_touches`` — canonical customers at exactly two manual touches this week:
          one more manual touch triggers a complaint (CON-003).
        """
        budget = client.get_budget()
        clock = client.get_clock()
        runtime_summary = client.get_customers_runtime_summary()
        # Read-only aggregates over the copilot's own SQLite ledgers (ADR-002: no in-place writes).
        with copilot_store.db.read_connection() as conn:
            turn_row = conn.execute(
                "SELECT COALESCE(SUM(model_cost_cents), 0) AS model_cost_cents, "
                "COUNT(*) AS assistant_turns FROM conversations WHERE role = 'assistant'"
            ).fetchone()
            approval_rows = conn.execute("SELECT event, COUNT(*) AS n FROM approval_events GROUP BY event").fetchall()
        totals = {
            "model_cost_cents": turn_row["model_cost_cents"],
            "assistant_turns": turn_row["assistant_turns"],
            "approvals_by_event": {str(r["event"]): int(r["n"]) for r in approval_rows},
        }

        spent_cents = int(budget.get("spent_cents") or 0)
        week_start = str(budget.get("week_start") or clock.get("week_start") or "")
        try:
            days_elapsed = min(
                7, max(1, (parse_utc_iso(clock["current_utc"]).date() - date.fromisoformat(week_start)).days + 1)
            )
        except (KeyError, ValueError, TypeError):
            days_elapsed = 7
        run_rate_cents = round(spent_cents / days_elapsed)
        projected_spend_cents = run_rate_cents * 7

        collected_cents = sum(
            int(paid) for invoices in runtime_summary.get("paid_by_customer", {}).values() for paid in invoices.values()
        )
        cost_per_dollar_cents = round(spent_cents * 100 / collected_cents) if collected_cents > 0 else 0

        model_cost_cents = int(totals["model_cost_cents"])
        assistant_turns = int(totals["assistant_turns"])
        model_cost_per_turn_cents = round(model_cost_cents / assistant_turns) if assistant_turns else 0

        # Successful turns only; replayed/failed turns are not part of the routing mix.
        deterministic_turns = 0
        llm_turns = 0
        for key, value in metrics.snapshot().get("counters", {}).items():
            if not (key.startswith("chat_turns_total{") and "outcome=ok" in key):
                continue
            if "llm_provider=remote:" in key:
                llm_turns += int(value)
            else:
                deterministic_turns += int(value)
        total_turns = deterministic_turns + llm_turns
        deterministic_turn_pct = round(100 * deterministic_turns / total_turns, 1) if total_turns else 0.0

        approvals = totals["approvals_by_event"]
        consumed = int(approvals.get("consumed", 0))
        rejected = int(approvals.get("rejected", 0))
        approval_rate_bps = round(10000 * consumed / (consumed + rejected)) if (consumed + rejected) else 0

        at_two = []
        for customer in store.list_customers():
            cid = customer["customer_id"]
            try:
                if int(client.get_customer_oltp_snapshot(cid).get("manual_touches_this_week") or 0) == 2:
                    at_two.append(cid)
            except Exception:  # a customer whose runtime state vanished mid-read is simply skipped
                continue

        return {
            "week_start": week_start,
            "current_utc": clock.get("current_utc"),
            "days_elapsed": days_elapsed,
            "days_in_week": 7,
            "spent_cents": spent_cents,
            "week_run_rate_cents": run_rate_cents,
            "projected_spend_cents": projected_spend_cents,
            "weekly_limit_cents": int(budget.get("weekly_limit_cents") or 0),
            "spend_by_mechanism": budget.get("by_mechanism") or {},
            "collected_cents": collected_cents,
            "cost_per_dollar_collected_cents": cost_per_dollar_cents,
            "model_cost_cents": model_cost_cents,
            "assistant_turns": assistant_turns,
            "model_cost_per_turn_cents": model_cost_per_turn_cents,
            "deterministic_turns": deterministic_turns,
            "llm_turns": llm_turns,
            "total_turns": total_turns,
            "deterministic_turn_pct": deterministic_turn_pct,
            "approvals_issued": int(approvals.get("issued", 0)),
            "approvals_consumed": consumed,
            "approvals_rejected": rejected,
            "approval_rate_bps": approval_rate_bps,
            "customers_at_two_touches": len(at_two),
            "customer_ids_at_two_touches": at_two,
        }

    @app.get("/api/customers")
    def list_customers() -> dict[str, Any]:
        customers = store.list_customers()
        runtime_summary = client.get_customers_runtime_summary()
        paid_by_cust = runtime_summary.get("paid_by_customer", {})
        state_rows = runtime_summary.get("states", {})

        enriched = []
        for c in customers:
            cid = c["customer_id"]
            cust_paid = paid_by_cust.get(cid, {})
            if cust_paid:
                invs = store.get_customer_invoices(cid)
                eff_out = sum(max(0, int(i["outstanding_cents"]) - cust_paid.get(i["invoice_id"], 0)) for i in invs)
                still_overdue = [
                    i
                    for i in invs
                    if i["is_overdue"] and int(i["outstanding_cents"]) > cust_paid.get(i["invoice_id"], 0)
                ]
                eff_ov = sum(int(i["outstanding_cents"]) - cust_paid.get(i["invoice_id"], 0) for i in still_overdue)
                eff_dpd = max((int(i["days_past_due"]) for i in still_overdue), default=0)
            else:
                eff_out = int(c["outstanding_cents"])
                eff_ov = int(c["overdue_cents"])
                eff_dpd = int(c.get("max_days_past_due") or 0) if eff_ov > 0 else 0
            st = state_rows.get(cid, {})
            enriched.append(
                {
                    **c,
                    "effective_outstanding_cents": eff_out,
                    "effective_overdue_cents": eff_ov,
                    "effective_max_days_past_due": eff_dpd,
                    "complaints_count": int(st.get("complaints_count", 0)),
                    "churned": bool(st.get("churned", 0)),
                    "reminder_schedule": st.get("reminder_schedule", "standard"),
                }
            )
        # The export's fixed FX, so the worklist can rank USD and CAD balances on one scale (JUDGE-A-19).
        return {"customers": enriched, "count": len(enriched), "fx": {"USD_CAD": store.fx_usd_cad()}}

    @app.get("/api/customers/{customer_id}")
    def get_customer_detail(customer_id: str) -> dict[str, Any]:
        canon_cid = store.resolve_customer_id(customer_id)
        if not canon_cid:
            raise HTTPException(status_code=404, detail="Unknown customer.")
        ctx = retriever.retrieve(canon_cid, "summary")
        return {
            "customer": ctx.customer_360,
            "effective_outstanding_cents": ctx.effective_outstanding_cents,
            "effective_overdue_cents": ctx.effective_overdue_cents,
            "oldest_overdue_invoice": ctx.oldest_overdue_invoice,
            "invoices": ctx.invoices,
            "contacts": ctx.contacts,
            "settlements": ctx.settlements,
            "oltp": ctx.oltp_snapshot,
            "clock": client.get_clock(),
            "as_of_date": ctx.as_of_date,
        }

    def require_customer_id(customer_id: str) -> TenantScope:
        canon_cid = store.resolve_customer_id(customer_id)
        if not canon_cid:
            raise HTTPException(status_code=404, detail="Customer not found.")
        return as_tenant_scope(canon_cid)

    def require_recoverable_id(conversation_id: str) -> None:
        if not CONVERSATION_ID_RE.fullmatch(conversation_id):
            raise HTTPException(status_code=404, detail="Conversation ID is not supported in history URLs.")

    @app.get("/api/customers/{customer_id}/conversations")
    def list_conversations(
        customer_id: str,
        q: HistorySearch = "",
        include_archived: bool = False,
        limit: HistoryLimit = 50,
        offset: HistoryOffset = 0,
    ) -> dict[str, Any]:
        try:
            return {
                "conversations": copilot_store.list_conversations(
                    require_customer_id(customer_id),
                    q=q,
                    include_archived=include_archived,
                    limit=limit,
                    offset=offset,
                )
            }
        except DomainError as err:
            raise HTTPException(status_code=err.status_code, detail=err.detail) from err

    @app.get("/api/customers/{customer_id}/conversations/{conversation_id:path}")
    def conversation_detail(
        customer_id: str,
        conversation_id: str,
        before: HistoryBefore = None,
        limit: HistoryLimit = 50,
    ) -> dict[str, Any]:
        require_recoverable_id(conversation_id)
        try:
            return copilot_store.conversation_detail(
                require_customer_id(customer_id),
                conversation_id,
                before_message_id=before,
                limit=limit,
            )
        except DomainError as err:
            raise HTTPException(status_code=err.status_code, detail=err.detail) from err

    @app.patch("/api/customers/{customer_id}/conversations/{conversation_id:path}")
    def patch_conversation(customer_id: str, conversation_id: str, payload: ConversationMetaPatch) -> dict[str, Any]:
        require_recoverable_id(conversation_id)
        try:
            return copilot_store.update_conversation_meta(
                require_customer_id(customer_id),
                conversation_id,
                **payload.model_dump(exclude_unset=True),
            )
        except DomainError as err:
            raise HTTPException(status_code=err.status_code, detail=err.detail) from err

    @app.get("/api/customers/{customer_id}/approvals")
    def list_approvals(
        customer_id: str,
        state: ApprovalStateFilter = "recent",
        limit: HistoryLimit = 50,
        offset: HistoryOffset = 0,
    ) -> dict[str, Any]:
        try:
            return {
                "approvals": copilot_store.list_approvals(
                    require_customer_id(customer_id), state=state, limit=limit, offset=offset
                )
            }
        except DomainError as err:
            raise HTTPException(status_code=err.status_code, detail=err.detail) from err

    @app.post("/chat")
    def chat_endpoint(
        payload: ChatRequest,
        request: Request,
        x_customer_id: str | None = Header(default=None, alias="X-Customer-Id"),
        x_simulate_model_seconds: str | None = Header(default=None, alias="X-Simulate-Model-Seconds"),
    ) -> JSONResponse:
        client_ip = request.client.host if request.client else "127.0.0.1"
        ip_allowed, ip_retry = ip_limiter.consume((client_ip, "*"))
        if not ip_allowed:
            return JSONResponse(
                status_code=429,
                content={"detail": "Rate limit exceeded for this client. Please retry later."},
                headers={"Retry-After": str(ip_retry)},
            )
        if len(request.headers.getlist("X-Customer-Id")) > 1:
            # Two headers would be joined with a comma or resolved ambiguously: refuse outright.
            raise HTTPException(status_code=400, detail="Exactly one X-Customer-Id header is allowed.")
        if not x_customer_id or not x_customer_id.strip():
            raise HTTPException(status_code=400, detail="Missing X-Customer-Id header.")

        raw_cid = x_customer_id.strip()
        if not CUSTOMER_ID_RE.match(raw_cid):
            raise HTTPException(status_code=400, detail="Malformed X-Customer-Id header.")

        resolved_cid = store.resolve_customer_id(raw_cid)
        if not resolved_cid:
            raise HTTPException(status_code=404, detail="Unknown or soft-deleted X-Customer-Id.")
        canon_cid: TenantScope = as_tenant_scope(resolved_cid)
        set_span_attributes(**{"quellbrook.customer_id": canon_cid})

        if payload.conversation_id is not None and not CONVERSATION_ID_RE.fullmatch(payload.conversation_id):
            raise HTTPException(
                status_code=400, detail="conversation_id must contain 1–128 ASCII letters, digits, '_' or '-'."
            )

        allowed, retry_after = limiter.consume((client_ip, canon_cid))
        if not allowed:
            return JSONResponse(
                status_code=429,
                content={"detail": "Rate limit exceeded. Please retry later."},
                headers={"Retry-After": str(retry_after)},
            )

        sim_secs: float | None = None
        # Chaos/latency hook: ignored entirely unless ENABLE_TEST_HOOKS=1 (never in production).
        if x_simulate_model_seconds and cfg.enable_test_hooks:
            try:
                sim_secs = float(x_simulate_model_seconds)
            except ValueError:
                sim_secs = None
            if sim_secs is None or not math.isfinite(sim_secs) or not 0 < sim_secs <= MAX_SIMULATED_MODEL_SECONDS:
                raise HTTPException(
                    status_code=400,
                    detail=f"X-Simulate-Model-Seconds must be a number in (0, {MAX_SIMULATED_MODEL_SECONDS:g}].",
                )

        if payload.invoice_number is not None and not any(
            invoice["number"] == payload.invoice_number for invoice in store.get_customer_invoices(canon_cid)
        ):
            raise HTTPException(status_code=400, detail="Invoice context does not belong to this customer.")

        try:
            res = agent.handle_chat(
                customer_id=canon_cid,
                message=payload.message,
                conversation_id=payload.conversation_id,
                approval_id=payload.approval_id,
                require_approval_target=payload.require_approval_target,
                simulated_model_seconds=sim_secs,
                invoice_number=payload.invoice_number,
                origin_tab=payload.origin_tab,
                client_request_id=payload.client_request_id,
            )
            # While a refused refresh leaves older data serving, every answer says so (ARCH-46).
            return JSONResponse(
                status_code=200, content={**res, "data_notice": data_refresh_status(Path(cfg.medallion_dir))["notice"]}
            )
        except ToolboxUnavailableError:
            raise
        except DomainError as err:
            # A duplicate of a turn still running (ARCH-21) says when to retry for the stored answer.
            retry_after = getattr(err, "retry_after_seconds", None)
            headers = {"Retry-After": str(retry_after)} if retry_after else None
            raise HTTPException(status_code=err.status_code, detail=err.detail, headers=headers) from err
        except RemoteLLMError as err:
            # LLM_MODE=remote has no fallback; the time the failed call used was already billed.
            raise HTTPException(status_code=502, detail="The language model call failed (LLM_MODE=remote).") from err

    return app


create_chat_app = create_copilot_app
app = create_copilot_app(eager_init=False)
