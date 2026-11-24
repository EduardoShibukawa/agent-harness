"""HTTP-layer helpers for the copilot app: constants, middleware, request models, query aliases."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Annotated, Any, Literal
from urllib.parse import urlsplit

from fastapi import Query
from pydantic import BaseModel, ConfigDict, Field, field_validator, model_validator
from starlette.types import ASGIApp, Message, Receive, Scope, Send

from common.limits import (
    HISTORY_MAX_LIMIT,
    MAX_BODY_BYTES,
    MAX_MESSAGE_CHARS,
    SQLITE_MAX_INT,
)
from src.copilot.store.text import normalize_conversation_title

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
