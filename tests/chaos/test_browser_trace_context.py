"""ATR-005 / plan §7.1 — browser trace context is never trusted.

Every request the browser makes directly (`/chat`, `/api/*`, the collector-UI `/altpay/*` routes) may
carry `traceparent`/`tracestate`/`baggage`; the chat service strips those before starting its SERVER
span, so the span is a fresh root and a hostile caller cannot inject a trace id. Only a *sampled* span
is echoed back as `X-Trace-Id`, and `X-Request-Id` is always present. Chat -> toolbox propagation is a
server-to-server concern and is deliberately unaffected.
"""

from __future__ import annotations

import json
from typing import Callable, Iterator

import pytest
from fastapi.testclient import TestClient
from opentelemetry.sdk.trace import ReadableSpan
from opentelemetry.sdk.trace.export.in_memory_span_exporter import InMemorySpanExporter
from opentelemetry.trace import SpanKind

from common import tracing

# A well-formed W3C traceparent whose trace id we control, so we can prove it was NOT continued.
INBOUND_TRACE_ID = "0af7651916cd43dd8448eb211c80319c"
INBOUND_SPAN_ID = "b7ad6b7169203331"
TRACEPARENT = f"00-{INBOUND_TRACE_ID}-{INBOUND_SPAN_ID}-01"


@pytest.fixture()
def spans(monkeypatch: pytest.MonkeyPatch) -> Iterator[InMemorySpanExporter]:
    monkeypatch.delenv("OTEL_EXPORTER_OTLP_ENDPOINT", raising=False)
    monkeypatch.delenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", raising=False)
    monkeypatch.delenv("OTEL_SERVICE_NAME", raising=False)
    exporter = InMemorySpanExporter()
    tracing.install_exporter(exporter)
    try:
        yield exporter
    finally:
        tracing.reset_tracing()


@pytest.fixture()
def tracing_off(monkeypatch: pytest.MonkeyPatch) -> Iterator[None]:
    monkeypatch.delenv("OTEL_EXPORTER_OTLP_ENDPOINT", raising=False)
    monkeypatch.delenv("OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", raising=False)
    tracing.reset_tracing()
    try:
        yield
    finally:
        tracing.reset_tracing()


def _server_span_for(exporter: InMemorySpanExporter, request_id: str) -> ReadableSpan:
    (span,) = [
        s
        for s in exporter.get_finished_spans()
        if s.kind == SpanKind.SERVER and (s.attributes or {}).get("quellbrook.request_id") == request_id
    ]
    return span


def _trace_id(span: ReadableSpan) -> str:
    assert span.context is not None
    return format(span.context.trace_id, "032x")


# --- pure helper --------------------------------------------------------------------------------------------
def test_strip_trace_context_removes_all_three_headers_case_insensitively() -> None:
    headers = {
        "Traceparent": TRACEPARENT,
        "tracestate": "vendor=value",
        "BAGGAGE": "k=v",
        "X-Customer-Id": "cus_iufrdrca",
        "X-Request-Id": "req_abc",
    }
    stripped = tracing.strip_trace_context(headers)
    assert stripped == {"X-Customer-Id": "cus_iufrdrca", "X-Request-Id": "req_abc"}
    # The original mapping is left intact (the helper returns a copy).
    assert headers["Traceparent"] == TRACEPARENT


def test_sampled_trace_id_none_without_a_span() -> None:
    assert tracing.sampled_trace_id(None) is None


# --- browser routes: inbound trace context is discarded ------------------------------------------------------
def test_api_route_does_not_continue_inbound_trace(
    chat_app_factory: Callable[..., TestClient], spans: InMemorySpanExporter
) -> None:
    res = chat_app_factory().post(
        "/api/client-events",
        json={"type": "error", "message": "boom", "ui_impl": "legacy"},
        headers={"traceparent": TRACEPARENT, "tracestate": "vendor=value", "baggage": "k=v"},
    )
    assert res.status_code == 204
    span = _server_span_for(spans, res.headers["X-Request-Id"])
    # A fresh root, not a child of the presented (hostile) trace id.
    assert _trace_id(span) != INBOUND_TRACE_ID
    # None of the injected values leak into recorded span attributes.
    recorded = json.dumps(dict(span.attributes or {}), default=str)
    assert INBOUND_TRACE_ID not in recorded
    assert "vendor=value" not in recorded
    assert "k=v" not in recorded


def test_chat_route_does_not_continue_inbound_trace(
    chat_app_factory: Callable[..., TestClient], spans: InMemorySpanExporter
) -> None:
    res = chat_app_factory().post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca", "traceparent": TRACEPARENT},
        json={"message": "What do they owe?"},
    )
    assert res.status_code == 200
    span = _server_span_for(spans, res.headers["X-Request-Id"])
    assert _trace_id(span) != INBOUND_TRACE_ID


# --- non-browser routes still honour inbound context (chat -> toolbox propagation untouched) ------------------
def test_non_browser_route_still_continues_inbound_trace(
    chat_app_factory: Callable[..., TestClient], spans: InMemorySpanExporter
) -> None:
    # `/` is not a browser-origin route (only /chat, /api/* and UI /altpay/* are), so its inbound
    # traceparent must be honoured — proving stripping is narrowly scoped and propagation still works.
    res = chat_app_factory().get("/", headers={"traceparent": TRACEPARENT})
    assert res.status_code == 200
    span = _server_span_for(spans, res.headers["X-Request-Id"])
    assert _trace_id(span) == INBOUND_TRACE_ID


# --- X-Trace-Id only when sampled; X-Request-Id always -------------------------------------------------------
def test_no_trace_id_header_for_unsampled_probe_path(
    chat_app_factory: Callable[..., TestClient], spans: InMemorySpanExporter
) -> None:
    # /health is an UNSAMPLED_PATH, so even with tracing installed no X-Trace-Id is emitted.
    res = chat_app_factory().get("/health")
    assert res.status_code == 200
    assert "X-Trace-Id" not in res.headers


def test_trace_id_header_matches_sampled_server_span(
    chat_app_factory: Callable[..., TestClient], spans: InMemorySpanExporter
) -> None:
    res = chat_app_factory().post("/api/client-events", json={"type": "error", "message": "boom", "ui_impl": "legacy"})
    assert res.status_code == 204
    span = _server_span_for(spans, res.headers["X-Request-Id"])
    assert res.headers["X-Trace-Id"] == _trace_id(span)


def test_no_trace_id_header_when_tracing_off(chat_app_factory: Callable[..., TestClient], tracing_off: None) -> None:
    res = chat_app_factory().post("/api/client-events", json={"type": "error", "message": "boom", "ui_impl": "legacy"})
    assert res.status_code == 204
    assert "X-Trace-Id" not in res.headers
    # X-Request-Id is independent of tracing and always present.
    assert res.headers["X-Request-Id"]


def test_request_id_always_present(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().get("/")
    assert res.headers["X-Request-Id"]
