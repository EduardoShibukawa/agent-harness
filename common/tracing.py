# pyright: reportPossiblyUnboundVariable=false
# (The OTel names below are imported in a guarded block and used only behind `tracing_enabled()`, which is
# false whenever that import failed.)
"""Distributed OpenTelemetry tracing shared by the chat service and the AltPay toolbox (ADR-006, SPEC-006 §2).

A neutral leaf (imports neither `src/`, `altpay/` nor `etl/`). Fail-open and a no-op by default:

- With `OTEL_EXPORTER_OTLP_ENDPOINT` unset (and no test exporter installed) nothing is exported, no
  network call is made and every helper returns after one cached boolean check (ATR-T05).
- Without the `opentelemetry` packages installed the module still imports and stays a no-op.
- It owns its own `TracerProvider` instances (one per service name, sharing one span processor) and never
  calls `opentelemetry.trace.set_tracer_provider`, so Langfuse v5's own provider is untouched.

Span attributes go through `safe_attributes()`, which drops secret-looking keys and redacts the values of
`ALTPAY_INTERNAL_TOKEN`, `LLM_API_KEY`, `JEV_API_KEY`, `LANGFUSE_SECRET_KEY` and any bearer credential
(ATR-T04). Headers are never recorded on spans.

The Pi adapter layer (GOV-004 / agent-harness WS3b) instruments one agent run with the same SDK: a
`TRACEPARENT`/`TRACESTATE` pair seeded by `hkit run start` continues the run's trace, and the optional
`AGENT_RUN` OTLP JSONL sink mirrors `hkit-core`'s file exporter so `hkit run end` can aggregate spans
from Rust and Python side by side. Nothing here starts a global provider: the run-scoped adapter is
installed only when `install_agent_exporter()` is called (tests, or a harness entry point).
"""

from __future__ import annotations

import json
import os
import re
import secrets
import threading
from contextlib import contextmanager
from contextvars import ContextVar
from pathlib import Path
from typing import Any, Iterator, Mapping, MutableMapping

SERVICE_CHAT = "quellbrook-chat"
SERVICE_TOOLBOX = "quellbrook-toolbox"
REQUEST_ID_HEADER = "X-Request-Id"
REQUEST_ID_RE = re.compile(r"^[A-Za-z0-9._:-]{1,64}$")
# Probe and scrape paths: traced with an unsampled context so kubelet probes never flood Jaeger, and the
# toolbox calls they make inherit the "not sampled" flag through `traceparent`.
UNSAMPLED_PATHS = frozenset({"/health", "/metrics"})

# Inbound W3C trace-context headers the browser must never be trusted for (plan §7.1): the chat service
# strips these on browser-origin routes and starts its own root span. Propagation chat -> toolbox is
# untouched because it is produced by `client_span`'s injector, never read from the inbound request.
TRACE_CONTEXT_HEADERS = ("traceparent", "tracestate", "baggage")

SECRET_ENV_VARS = ("ALTPAY_INTERNAL_TOKEN", "LLM_API_KEY", "JEV_API_KEY", "LANGFUSE_SECRET_KEY")
_SECRET_KEY_PARTS = ("token", "secret", "authorization", "api_key", "apikey", "password", "cookie")
# GenAI token usage counters are OTel semantic-convention names (`gen_ai.usage.*_tokens`): they are
# counts, not credentials. Exempt them from the secret-key guard while still dropping every other
# token-bearing key (ATR-T04).
_GEN_AI_USAGE_RE = re.compile(r"^gen_ai\.usage\.(input|output)_tokens$")
_BEARER_RE = re.compile(r"(?i)\bbearer\s+\S+")
REDACTED = "[redacted]"

# The one request-correlation id of the current execution context. `src.observability` binds it (as
# `observability_scope`) and `altpay.client` reads it to forward `X-Request-Id` to the toolbox.
REQUEST_ID_VAR: ContextVar[str | None] = ContextVar("alti_request_id", default=None)

try:  # pragma: no cover - exercised only when the optional packages are absent
    from opentelemetry import context as otel_context
    from opentelemetry import trace as otel_trace
    from opentelemetry.propagators.textmap import DefaultGetter
    from opentelemetry.sdk.resources import Resource
    from opentelemetry.sdk.trace import SpanProcessor, TracerProvider
    from opentelemetry.sdk.trace.export import BatchSpanProcessor, SimpleSpanProcessor
    from opentelemetry.sdk.trace.sampling import ALWAYS_ON, ParentBased
    from opentelemetry.trace import NonRecordingSpan, SpanContext, SpanKind, Status, StatusCode, TraceFlags
    from opentelemetry.trace.propagation.tracecontext import TraceContextTextMapPropagator

    _OTEL_AVAILABLE = True
except Exception:  # noqa: BLE001 - any import failure means "tracing off", never a crash
    _OTEL_AVAILABLE = False


def new_request_id() -> str:
    return f"req_{secrets.token_hex(6)}"


def accepted_request_id(presented: str | None) -> str:
    """The caller's `X-Request-Id` when well-formed, else a fresh `req_<12hex>`."""
    value = (presented or "").strip()
    return value if REQUEST_ID_RE.match(value) else new_request_id()


def current_request_id() -> str | None:
    return REQUEST_ID_VAR.get()


# Configuration -------------------------------------------------------------------------------------------
class _State:
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.configured = False
        self.enabled = False
        self.processor: Any = None
        self.providers: dict[str, Any] = {}
        # The Pi adapter's own OTLP JSONL sink (`agent.run` spans); `None` until installed.
        self.agent_exporter: Any = None


_state = _State()


def _traces_endpoint() -> str:
    explicit = os.getenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "").strip()
    if explicit:
        return explicit
    base = os.getenv("OTEL_EXPORTER_OTLP_ENDPOINT", "").strip()
    if not base:
        return ""
    return base if base.rstrip("/").endswith("/v1/traces") else f"{base.rstrip('/')}/v1/traces"


def _ensure_configured() -> bool:
    if _state.configured:
        return _state.enabled
    with _state.lock:
        if _state.configured:
            return _state.enabled
        _state.configured = True
        endpoint = _traces_endpoint()
        if not (_OTEL_AVAILABLE and endpoint):
            _state.enabled = False
            return False
        try:
            from opentelemetry.exporter.otlp.proto.http.trace_exporter import OTLPSpanExporter

            _state.processor = BatchSpanProcessor(OTLPSpanExporter(endpoint=endpoint))
            _state.enabled = True
        except Exception:  # noqa: BLE001 - a broken exporter turns tracing off, never the service
            _state.processor = None
            _state.enabled = False
        return _state.enabled


def tracing_enabled() -> bool:
    """One cached check: true only with an OTLP endpoint (or a test exporter) and the SDK installed."""
    return _state.enabled if _state.configured else _ensure_configured()


def install_exporter(exporter: Any) -> None:
    """Route every span to `exporter` synchronously (tests: `InMemorySpanExporter`). Replaces any config."""
    if not _OTEL_AVAILABLE:
        raise RuntimeError("opentelemetry-sdk is not installed")
    with _state.lock:
        _shutdown_locked()
        _state.processor = SimpleSpanProcessor(exporter)
        _state.enabled = True
        _state.configured = True


def install_agent_exporter(exporter: Any) -> None:
    """Attach the Pi adapter's own synchronous sink for `agent.*` spans (the hkit file exporter).

    The chat service keeps its regular OTLP export untouched: agent spans go to both the configured
    processor and this sink, mirroring `hkit-core`'s JSONL file so `hkit run end` can aggregate them.
    """
    if not _OTEL_AVAILABLE:
        raise RuntimeError("opentelemetry-sdk is not installed")
    with _state.lock:
        _state.agent_exporter = exporter
        # A provider already built by an earlier call has no agent processor yet: add one so the
        # sink works regardless of provider/exporter installation order.
        provider = _state.providers.get(AGENT_SERVICE)
        if provider is not None:
            provider.add_span_processor(SimpleSpanProcessor(exporter))


def reset_tracing() -> None:
    """Drop providers and processors; the next call re-reads the environment (tests)."""
    with _state.lock:
        _shutdown_locked()
        _state.configured = False
        _state.enabled = False
        _state.agent_exporter = None


def _shutdown_locked() -> None:
    for provider in _state.providers.values():
        try:
            provider.shutdown()
        except Exception:  # noqa: BLE001
            pass
    _state.providers = {}
    _state.processor = None


def service_name(default: str) -> str:
    return os.getenv("OTEL_SERVICE_NAME", "").strip() or default


def _tracer(service: str) -> Any:
    provider = _state.providers.get(service)
    if provider is None:
        with _state.lock:
            provider = _state.providers.get(service)
            if provider is None:
                provider = TracerProvider(
                    resource=Resource.create({"service.name": service}), sampler=ParentBased(ALWAYS_ON)
                )
                processor: SpanProcessor | None = _state.processor
                if processor is not None:
                    provider.add_span_processor(processor)
                # The hkit JSONL sink is the Pi adapter's own: only the `agent.pi` provider exports
                # there, so the chat/toolbox OTLP stream is never duplicated.
                agent_exporter = _state.agent_exporter
                if agent_exporter is not None and service == AGENT_SERVICE:
                    provider.add_span_processor(SimpleSpanProcessor(agent_exporter))
                _state.providers[service] = provider
    return provider.get_tracer("quellbrook.tracing")


# Secret hygiene -----------------------------------------------------------------------------------------
def _secret_values() -> list[str]:
    return [v for v in (os.getenv(name, "") for name in SECRET_ENV_VARS) if len(v) >= 4]


def _scrub(value: str, secret_values: list[str]) -> str:
    for secret in secret_values:
        if secret in value:
            value = value.replace(secret, REDACTED)
    return _BEARER_RE.sub(REDACTED, value)


def safe_attributes(attributes: Mapping[str, Any]) -> dict[str, Any]:
    """Span-safe attributes: no `None`, no secret-looking keys, no secret values, OTel-compatible types."""
    secret_values = _secret_values()
    safe: dict[str, Any] = {}
    for key, value in attributes.items():
        if value is None:
            continue
        gen_ai_counter = bool(_GEN_AI_USAGE_RE.match(key))
        if not gen_ai_counter and any(part in key.lower() for part in _SECRET_KEY_PARTS):
            continue
        if isinstance(value, bool | int | float):
            safe[key] = value
        elif isinstance(value, list | tuple):
            safe[key] = [_scrub(str(v), secret_values) for v in value]
        else:
            safe[key] = _scrub(str(value), secret_values)
    return safe


# Spans ------------------------------------------------------------------------------------------------------
class _HeaderGetter(DefaultGetter if _OTEL_AVAILABLE else object):  # type: ignore[misc]
    """Case-insensitive lookup over a plain or Starlette header mapping."""

    def get(self, carrier: Any, key: str) -> list[str] | None:
        value = carrier.get(key) if hasattr(carrier, "get") else None
        if value is None:
            value = carrier.get(key.lower()) if hasattr(carrier, "get") else None
        return [value] if isinstance(value, str) else None


_GETTER: Any = _HeaderGetter() if _OTEL_AVAILABLE else None
_PROPAGATOR: Any = TraceContextTextMapPropagator() if _OTEL_AVAILABLE else None


def _unsampled_context() -> Any:
    span_context = SpanContext(
        trace_id=secrets.randbits(128) or 1,
        span_id=secrets.randbits(64) or 1,
        is_remote=False,
        trace_flags=TraceFlags(TraceFlags.DEFAULT),
    )
    return otel_trace.set_span_in_context(NonRecordingSpan(span_context))


@contextmanager
def server_span(service: str, method: str, path: str, headers: Mapping[str, str]) -> Iterator[Any]:
    """The inbound `SERVER` span for one request, continuing the caller's W3C `traceparent`.

    Yields the span (rename it with `name_server_span` once the route is known), or `None` when tracing
    is off. The caller's headers are read for propagation only and never recorded.
    """
    if not tracing_enabled():
        yield None
        return
    if path in UNSAMPLED_PATHS:
        token = otel_context.attach(_unsampled_context())
        try:
            yield None
        finally:
            otel_context.detach(token)
        return
    parent = _PROPAGATOR.extract(headers, getter=_GETTER)
    # `hkit run start` seeds its W3C carrier into the worker's environment, not into the browser
    # request (whose trace headers are deliberately stripped above). Continue that trusted trace
    # when the inbound headers carry no parent, so the HTTP span and the agent run share a trace.
    if not otel_trace.get_current_span(parent).get_span_context().is_valid:
        parent = agent_parent_context() or parent
    attributes = safe_attributes({"http.request.method": method, "url.path": path})
    rid = current_request_id()
    if rid:
        attributes["quellbrook.request_id"] = rid
    # Fix the cross-context parent chain: when a caller (hkit/remote) seeded TRACEPARENT, the
    # extracted remote context must parent only the SERVER span. Passing it to
    # `start_as_current_span(context=...)` would make it current for every child span in the
    # request, turning agent.run/tool.call/llm.call into siblings of POST /chat. Attach the
    # remote context for the duration of server-span creation so its children inherit the
    # SERVER span, not the remote parent.
    if parent is not None:
        token = otel_context.attach(parent)
        try:
            with _tracer(service).start_as_current_span(
                f"{method} {path}", kind=SpanKind.SERVER, attributes=attributes
            ) as span:
                yield span
        finally:
            otel_context.detach(token)
        return
    with _tracer(service).start_as_current_span(
        f"{method} {path}", kind=SpanKind.SERVER, attributes=attributes
    ) as span:
        yield span


def name_server_span(span: Any, method: str, route: str | None, status_code: int) -> None:
    """Name the span `<METHOD> <route template>` and record the status (5xx marks it as an error)."""
    if span is None:
        return
    try:
        # Bounded cardinality: the route template, never the raw path (`unmatched` for 404 scans).
        span.update_name(f"{method} {route or 'unmatched'}")
        if route:
            span.set_attribute("http.route", route)
        span.set_attribute("http.response.status_code", int(status_code))
        if status_code >= 500:
            span.set_status(Status(StatusCode.ERROR))
    except Exception:  # noqa: BLE001 - tracing never fails a request
        pass


@contextmanager
def client_span(
    service: str, method: str, path: str, headers: MutableMapping[str, str], *, peer_service: str = SERVICE_TOOLBOX
) -> Iterator[Any]:
    """An outbound `CLIENT` span; fills `headers` with `traceparent`/`tracestate` and `X-Request-Id`.

    `X-Request-Id` is forwarded even with tracing off, so request correlation survives the hop.
    """
    rid = current_request_id()
    if rid:
        headers[REQUEST_ID_HEADER] = rid
    if not tracing_enabled():
        yield None
        return
    attributes = safe_attributes(
        {"http.request.method": method, "url.path": path, "peer.service": peer_service, "quellbrook.request_id": rid}
    )
    with _tracer(service).start_as_current_span(
        f"{method} {path}", kind=SpanKind.CLIENT, attributes=attributes
    ) as span:
        _PROPAGATOR.inject(headers)
        yield span


def record_client_status(span: Any, status_code: int) -> None:
    if span is None:
        return
    try:
        span.set_attribute("http.response.status_code", int(status_code))
        if status_code >= 500:
            span.set_status(Status(StatusCode.ERROR))
    except Exception:  # noqa: BLE001
        pass


@contextmanager
def internal_span(service: str, name: str, **attributes: Any) -> Iterator[Any]:
    """A child `INTERNAL` span (e.g. `llm.call`); a no-op without tracing."""
    if not tracing_enabled():
        yield None
        return
    with _tracer(service).start_as_current_span(
        name, kind=SpanKind.INTERNAL, attributes=safe_attributes(attributes)
    ) as span:
        yield span


def set_span_attributes(span: Any = None, **attributes: Any) -> None:
    """Set safe attributes on `span` (or the current span); silently does nothing without tracing."""
    if not tracing_enabled():
        return
    try:
        target = span if span is not None else otel_trace.get_current_span()
        if target.is_recording():
            target.set_attributes(safe_attributes(attributes))
    except Exception:  # noqa: BLE001
        pass


def log_correlation() -> dict[str, str]:
    """`otel_trace_id` / `otel_span_id` of the current sampled span, for structured log lines."""
    if not tracing_enabled():
        return {}
    try:
        span_context = otel_trace.get_current_span().get_span_context()
        if not (span_context.is_valid and span_context.trace_flags.sampled):
            return {}
        return {
            "otel_trace_id": format(span_context.trace_id, "032x"),
            "otel_span_id": format(span_context.span_id, "016x"),
        }
    except Exception:  # noqa: BLE001
        return {}


def strip_trace_context(headers: Mapping[str, str]) -> dict[str, str]:
    """A copy of `headers` with the inbound W3C trace-context headers removed.

    Browser-origin requests carry `traceparent`/`tracestate`/`baggage` that must never be trusted: the
    chat service strips them before the server span starts, so the span is a fresh root (plan §7.1).
    """
    return {key: value for key, value in headers.items() if key.lower() not in TRACE_CONTEXT_HEADERS}


def sampled_trace_id(span: Any) -> str | None:
    """The 32-hex trace id of `span` when it is recording and sampled, else `None`.

    The chat service returns this as the `X-Trace-Id` response header, and only when the span is
    sampled (plan §7.1): with tracing off, or an unsampled probe span, no header is set.
    """
    if span is None:
        return None
    try:
        span_context = span.get_span_context()
        if not (span_context.is_valid and span_context.trace_flags.sampled):
            return None
        return format(span_context.trace_id, "032x")
    except Exception:  # noqa: BLE001
        return None


@contextmanager
def detached_context() -> Iterator[None]:
    """Run a block outside the current OTel context (Langfuse emits its own traces, never under ours)."""
    if not _OTEL_AVAILABLE or not tracing_enabled():
        yield
        return
    token = otel_context.attach(otel_context.Context())
    try:
        yield
    finally:
        otel_context.detach(token)


# Pi adapter run traces (agent-harness WS3b) -------------------------------------------------------------
# `hkit run start` seeds these W3C carriers into the worker's environment; every span the adapter
# starts continues that trace, so Rust `agent.task` and Python `tool.call`/`llm.call`/`agent.run`
# spans share one trace id in Jaeger and in the run's OTLP JSONL file.
AGENT_SERVICE = "agent.pi"
AGENT_RUN_SPAN = "agent.run"
AGENT_TOOL_SPAN = "tool.call"
AGENT_LLM_SPAN = "llm.call"
# `hkit run end` aggregates the OTLP JSONL next to `trace.otlp.json` (hkit-core's own exporter).
AGENT_TRACE_SINK_ENV = "HKIT_OTLP_TRACE_FILE"
# W3C carriers seeded by `hkit run start` (also accepted in uppercase CLI-style env names).
TRACEPARENT_ENV = "TRACEPARENT"
TRACESTATE_ENV = "TRACESTATE"


class _EnvGetter:
    """Reads W3C trace context from an environment mapping (first value wins)."""

    def get(self, carrier: Any, key: str) -> list[str] | None:
        for name in (key, key.upper()):
            try:
                value = carrier.get(name)
            except Exception:  # noqa: BLE001 - a hostile mapping means "no parent"
                return None
            if isinstance(value, str) and value:
                return [value]
        return None

    def keys(self, carrier: Any) -> list[str]:  # pragma: no cover - unused by extraction
        try:
            return [str(k) for k in carrier.keys()]
        except Exception:  # noqa: BLE001
            return []


_ENV_GETTER: Any = _EnvGetter() if _OTEL_AVAILABLE else None
_PROPAGATOR: Any = TraceContextTextMapPropagator() if _OTEL_AVAILABLE else None


class OtlpJsonlFileExporter:
    """One OTLP/JSON line per batch, shaped exactly like `hkit-core`'s `OtlpJsonFileExporter`.

    Both exporters write the same `resourceSpans` mapping so `hkit run end`'s reader (and the
    collector's `filelog` receiver) parse Python and Rust spans with one code path.
    """

    def __init__(self, path: str | os.PathLike[str]) -> None:
        self.path = Path(path)

    def shutdown(self) -> Any:
        """No buffered state to flush (one file append per batch)."""
        return _export_success()

    def force_flush(self, timeout_millis: int = 30000) -> bool:  # noqa: ARG002 - SDK signature
        return True

    def export(self, batch: Any) -> Any:
        try:
            self._export(batch)
            return _export_success()
        except Exception as exc:  # noqa: BLE001 - tracing never fails the run
            return _export_failure(exc)

    def _export(self, batch: Any) -> None:
        scope_spans = []
        for span in batch:
            scope_spans.append(
                {
                    "scope": {"name": "quellbrook.tracing"},
                    "spans": [self._span_json(span)],
                }
            )
        payload = {
            "resourceSpans": [
                {
                    "scopeSpans": scope_spans,
                    "resource": {"attributes": [{"key": "service.name", "value": {"stringValue": AGENT_SERVICE}}]},
                }
            ]
        }
        self.path.parent.mkdir(parents=True, exist_ok=True)
        with open(self.path, "a", encoding="utf-8") as sink:
            sink.write(json.dumps(payload, default=str) + "\n")

    @staticmethod
    def _span_json(span: Any) -> dict[str, Any]:
        context = span.context
        events = [
            {
                "name": event.name,
                "timeUnixNano": str(int(event.timestamp)),
                "attributes": [
                    {"key": key, "value": _otlp_value(value)} for key, value in dict(event.attributes or {}).items()
                ],
            }
            for event in span.events
        ]
        status = span.status
        try:
            parent_id = format(span.parent.span_id, "016x")
        except Exception:  # noqa: BLE001 - a detached span has no parent
            parent_id = "0" * 16
        if status.status_code is StatusCode.ERROR:
            status_code = 2
        elif status.status_code is StatusCode.OK:
            status_code = 1
        else:
            status_code = 0
        return {
            "name": span.name,
            "traceId": format(context.trace_id, "032x"),
            "spanId": format(context.span_id, "016x"),
            "parentSpanId": parent_id,
            "kind": span.kind.value if hasattr(span.kind, "value") else int(span.kind),
            "flags": int(context.trace_flags),
            "startTimeUnixNano": str(int(span.start_time)),
            "endTimeUnixNano": str(int(span.end_time)),
            "attributes": [
                {"key": key, "value": _otlp_value(value)} for key, value in dict(span.attributes or {}).items()
            ],
            "events": events,
            "status": {"code": status_code},
        }


def _otlp_value(value: Any) -> dict[str, Any]:
    if isinstance(value, bool):
        return {"boolValue": value}
    if isinstance(value, int):
        return {"intValue": str(value)}
    if isinstance(value, float):
        return {"doubleValue": value}
    return {"stringValue": str(value)}


def _export_success() -> Any:
    from opentelemetry.sdk.trace.export import SpanExportResult

    return SpanExportResult.SUCCESS


def _export_failure(exc: Exception) -> Any:
    from opentelemetry.sdk.trace.export import SpanExportResult

    return SpanExportResult.FAILURE


def agent_parent_context() -> Any:
    """The W3C parent from the environment, or the active context when no carrier is seeded.

    A malformed `TRACEPARENT` is ignored (fail-open): the span becomes a fresh root instead of
    failing the turn. Never called with a browser-supplied header (`strip_trace_context` removes
    those before any server span starts).
    """
    if not _OTEL_AVAILABLE:
        return None
    carrier = {
        name: value.strip()
        for name, value in (
            (TRACEPARENT_ENV, os.getenv(TRACEPARENT_ENV, "")),
            (TRACESTATE_ENV, os.getenv(TRACESTATE_ENV, "")),
        )
        if value.strip()
    }
    if carrier.get(TRACEPARENT_ENV):
        return _PROPAGATOR.extract(carrier, getter=_ENV_GETTER)
    return None


def inject_agent_context(headers: MutableMapping[str, str]) -> None:
    """Fill `headers` with the active W3C `traceparent`/`tracestate` for a downstream HTTP call.

    Uses the SDK's global propagator exactly like `client_span`: the current agent/copilot span is
    encoded, never anything parsed from an untrusted inbound browser header. Key names are
    case-insensitive in HTTP clients (httpx/requests), so the canonical lowercase names are used.
    """
    if not _OTEL_AVAILABLE:
        return
    try:
        _PROPAGATOR.inject(headers)
    except Exception:  # noqa: BLE001 - propagation never fails the downstream call
        pass


def _agent_tracer() -> Any:
    """The `agent.pi` tracer; always available with the SDK, even without an OTLP endpoint.

    Without a sink the spans are simply dropped at the processor boundary (no provider is
    registered globally, so Langfuse's own provider is never touched).
    """
    return _tracer(AGENT_SERVICE)


@contextmanager
def agent_run_span(
    *,
    customer_id: str | None = None,
    approval_id: str | None = None,
    conversation_id: str | None = None,
    turn_id: str | None = None,
    **attributes: Any,
) -> Iterator[Any]:
    """The `agent.run` span for one agent action (Pi turn, tool call or approval), with run correlation.

    Continues the `TRACEPARENT` seeded by `hkit run start` when present; children inherit the context.
    `hkit.*` run keys (`orca.run_id`, `orca.worktree`, `orca.agent`) ride in the W3C `tracestate`, and
    the OTLP JSONL sink receives them through the SDK's span `trace_state`, so no secret and no
    customer message ever needs to be recorded here.
    """
    if not _OTEL_AVAILABLE:
        yield None
        return
    parent = agent_parent_context()
    attrs = safe_attributes(
        {
            "customer.id": customer_id,
            "approval.id": approval_id,
            "conversation.id": conversation_id,
            "turn.id": turn_id,
            "orca.agent": os.getenv("ORCA_AGENT", "pi"),
            **attributes,
        }
    )
    with _agent_tracer().start_as_current_span(
        AGENT_RUN_SPAN, context=parent, kind=SpanKind.INTERNAL, attributes=attrs
    ) as span:
        yield span


@contextmanager
def agent_tool_span(tool_name: str, **attributes: Any) -> Iterator[Any]:
    """The `tool.call` span with the WS1 `hook.pre`/`hook.post` events (circuit-breaker state)."""
    if not _OTEL_AVAILABLE:
        yield None
        return
    with _agent_tracer().start_as_current_span(
        AGENT_TOOL_SPAN,
        kind=SpanKind.INTERNAL,
        attributes=safe_attributes(
            {
                "code.function": tool_name,
                "code.namespace": "agent.tools",
                "hkit.phase": "pre",
                **attributes,
            }
        ),
    ) as span:
        span.add_event("hook.pre", {"hkit.rule_id": "pending", "hkit.decision": "pending"})
        try:
            yield span
        except Exception as exc:
            span.set_attribute("hkit.phase", "post")
            span.set_attribute("tool.error", str(exc))
            span.add_event("hook.post", {"hkit.circuit_breaker": "recorded"})
            span.set_status(Status(StatusCode.ERROR, str(exc)))
            raise
        else:
            span.set_attribute("hkit.phase", "post")
            span.set_attribute("tool.error", "")
            span.add_event("hook.post", {"hkit.circuit_breaker": "reset"})


@contextmanager
def agent_llm_span(model: str, purpose: str, **attributes: Any) -> Iterator[Any]:
    """The `llm.call` span (GenAI conventions) for one model call from the adapter path."""
    if not _OTEL_AVAILABLE:
        yield None
        return
    with _agent_tracer().start_as_current_span(
        AGENT_LLM_SPAN,
        kind=SpanKind.CLIENT,
        attributes=safe_attributes(
            {
                "gen_ai.system": AGENT_SERVICE,
                "gen_ai.request.model": model,
                "gen_ai.operation.name": "chat",
                "llm.purpose": purpose,
                **attributes,
            }
        ),
    ) as span:
        yield span


def set_agent_llm_usage(span: Any, usage: Mapping[str, Any] | None) -> None:
    """Record token usage on an `llm.call` span; accepts the client's own usage mapping shape."""
    if span is None or not isinstance(usage, Mapping):
        return
    input_tokens = usage.get("input_tokens")
    output_tokens = usage.get("output_tokens")
    if isinstance(input_tokens, int) or (isinstance(input_tokens, str) and input_tokens.isdigit()):
        span.set_attribute("gen_ai.usage.input_tokens", int(input_tokens))  # type: ignore[arg-type]
    if isinstance(output_tokens, int) or (isinstance(output_tokens, str) and output_tokens.isdigit()):
        span.set_attribute("gen_ai.usage.output_tokens", int(output_tokens))  # type: ignore[arg-type]


__all__ = [
    "AGENT_LLM_SPAN",
    "AGENT_RUN_SPAN",
    "AGENT_SERVICE",
    "AGENT_TOOL_SPAN",
    "AGENT_TRACE_SINK_ENV",
    "OtlpJsonlFileExporter",
    "REQUEST_ID_HEADER",
    "REQUEST_ID_VAR",
    "SERVICE_CHAT",
    "SERVICE_TOOLBOX",
    "TRACEPARENT_ENV",
    "TRACESTATE_ENV",
    "TRACE_CONTEXT_HEADERS",
    "accepted_request_id",
    "agent_llm_span",
    "agent_parent_context",
    "agent_run_span",
    "agent_tool_span",
    "client_span",
    "current_request_id",
    "detached_context",
    "install_agent_exporter",
    "install_exporter",
    "internal_span",
    "inject_agent_context",
    "log_correlation",
    "name_server_span",
    "new_request_id",
    "record_client_status",
    "reset_tracing",
    "safe_attributes",
    "sampled_trace_id",
    "server_span",
    "service_name",
    "set_agent_llm_usage",
    "set_span_attributes",
    "strip_trace_context",
    "tracing_enabled",
]
