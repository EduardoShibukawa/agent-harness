"""ATR-004 / plan §7.2 — the bounded `/api/client-events` browser-telemetry sink.

The endpoint is a strictly bounded, fixed-cardinality telemetry sink: oversized bodies are refused
before parsing, `message`/`stack` are truncated server-side, only fixed labels reach the counter,
malformed payloads get 422, a per-IP token bucket returns 429 under a burst, and — critically — a
client event never spends any AltPay budget.
"""

from __future__ import annotations

import logging
from typing import Any, Callable

import pytest
from fastapi.testclient import TestClient

from src.observability import metrics


class _Capture(logging.Handler):
    def __init__(self) -> None:
        super().__init__(level=logging.DEBUG)
        self.records: list[logging.LogRecord] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.records.append(record)

    def client_events(self) -> list[dict[str, Any]]:
        return [getattr(r, "fields", {}) for r in self.records if r.getMessage() == "client_event"]


@pytest.fixture()
def log_capture() -> Any:
    root = logging.getLogger("alti")
    cap = _Capture()
    root.addHandler(cap)
    try:
        yield cap
    finally:
        root.removeHandler(cap)


def _event(**overrides: Any) -> dict[str, Any]:
    payload: dict[str, Any] = {"type": "error", "message": "boom", "ui_impl": "legacy"}
    payload.update(overrides)
    return payload


def _counters() -> dict[str, int]:
    return dict(metrics.snapshot()["counters"])


# --- happy path: 204, no echo -------------------------------------------------------------------------------
def test_valid_event_returns_204_with_empty_body(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().post("/api/client-events", json=_event())
    assert res.status_code == 204
    assert res.content == b""


# --- body size bound (8 KB) ---------------------------------------------------------------------------------
def test_oversized_body_is_rejected_413(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().post("/api/client-events", json=_event(message="x" * (9 * 1024)))
    assert res.status_code == 413
    assert res.json()["detail"] == "Request body too large."


def test_body_just_under_limit_is_accepted(chat_app_factory: Callable[..., TestClient]) -> None:
    # ~7.4 KB message: under the 8 KB cap, so it must pass the middleware and be truncated by the handler.
    res = chat_app_factory().post("/api/client-events", json=_event(message="m" * (7 * 1024)))
    assert res.status_code == 204


# --- server-side truncation + fixed labels ------------------------------------------------------------------
def test_message_and_stack_are_truncated_and_labels_are_fixed(
    chat_app_factory: Callable[..., TestClient], log_capture: _Capture
) -> None:
    res = chat_app_factory().post(
        "/api/client-events",
        json=_event(
            message="m" * 900,
            stack="s" * 5000,
            route="some-unlisted-route",  # valid template, not in the allowlist -> "other"
            ui_impl="web",
        ),
    )
    assert res.status_code == 204
    events = log_capture.client_events()
    assert len(events) == 1
    fields = events[0]
    assert len(fields["message"]) == 500
    assert fields["message"] == "m" * 500
    assert len(fields["stack"]) == 4096
    assert fields["stack"] == "s" * 4096
    assert fields["route"] == "other"  # fixed label; the unlisted route never reaches the counter
    assert fields["source"] == "browser"
    assert fields["type"] == "error"
    assert fields["ui_impl"] == "web"


def test_allowed_route_keeps_its_fixed_label(
    chat_app_factory: Callable[..., TestClient], log_capture: _Capture
) -> None:
    res = chat_app_factory().post("/api/client-events", json=_event(route="invoices"))
    assert res.status_code == 204
    assert log_capture.client_events()[-1]["route"] == "invoices"


def test_counter_is_bounded_by_fixed_labels(chat_app_factory: Callable[..., TestClient]) -> None:
    client = chat_app_factory()
    before = _counters()
    client.post("/api/client-events", json=_event(route="not-listed", ui_impl="web"))
    after = _counters()
    key = "client_events_total{route=other,type=error,ui_impl=web}"
    assert after.get(key, 0) == before.get(key, 0) + 1
    # No client-events counter key may contain a raw message, a customer id, a trace id, or a
    # second label group — only the fixed {route,type,ui_impl} labels ever reach it.
    for counter_key in after:
        if counter_key.startswith("client_events_total"):
            assert "boom" not in counter_key
            assert "cus_" not in counter_key
            assert counter_key.count("{") == 1


# --- validation: malformed payloads get 422 ------------------------------------------------------------------
@pytest.mark.parametrize(
    "bad_event",
    [
        {"type": "info"},  # not in the fixed enum
        {"ui_impl": "mobile"},  # not in the fixed enum
        {"route": "Bad Route"},  # spaces fail the route-template pattern
        {"request_id": "bad id"},  # fails the request-id pattern
        {"trace_id": "not-hex"},  # fails the trace-id pattern
        {"message": "   "},  # blank
    ],
)
def test_malformed_event_is_rejected_422(
    chat_app_factory: Callable[..., TestClient], bad_event: dict[str, Any]
) -> None:
    res = chat_app_factory().post("/api/client-events", json=_event(**bad_event))
    assert res.status_code == 422


def test_extra_field_is_forbidden(chat_app_factory: Callable[..., TestClient]) -> None:
    res = chat_app_factory().post("/api/client-events", json=_event(customer_id="cus_other"))
    assert res.status_code == 422


# --- rate limiting ------------------------------------------------------------------------------------------
def test_burst_is_rate_limited_429(chat_app_factory: Callable[..., TestClient]) -> None:
    client = chat_app_factory()
    got_429 = False
    for _ in range(20):
        res = client.post("/api/client-events", json=_event())
        if res.status_code == 429:
            got_429 = True
            assert "Retry-After" in res.headers
            break
        assert res.status_code == 204
    assert got_429, "the client-events token bucket never rejected the burst"


def test_limiter_is_exposed_separately_on_app_state(chat_app_factory: Callable[..., TestClient]) -> None:
    client = chat_app_factory()
    limiter = client.app.state.client_events_limiter
    assert limiter.requests_per_minute == 30
    assert limiter.capacity == 10


# --- budget exemption ---------------------------------------------------------------------------------------
def test_client_event_spends_no_budget(chat_app_factory: Callable[..., TestClient]) -> None:
    client = chat_app_factory()
    before = client.get("/altpay/budget").json()["spent_cents"]
    for _ in range(5):
        assert client.post("/api/client-events", json=_event()).status_code == 204
    after = client.get("/altpay/budget").json()["spent_cents"]
    assert after == before
