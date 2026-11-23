"""Unit tests for scripts/trace_lookup.py — the local-log and Jaeger lookup modes.

Hermetic: the log is a pytest tmp_path file and the Jaeger response is a monkeypatched
``urlopen``; nothing touches the network or a real server log.
"""

from __future__ import annotations

import json
from typing import Any

import pytest

from scripts import trace_lookup as tl

REQUEST_ID = "req_abc123def456"
TRACE_ID = "0123456789abcdef0123456789abcdef"


# -----------------------------------------------------------------------------------------------------------
# fixtures / helpers
# -----------------------------------------------------------------------------------------------------------
def _record(ts: str, event: str, **fields: Any) -> dict[str, Any]:
    record: dict[str, Any] = {
        "ts": ts,
        "level": "INFO",
        "logger": "alti.copilot.agent",
        "event": event,
        "request_id": REQUEST_ID,
        "otel_trace_id": TRACE_ID,
    }
    record.update(fields)
    return record


@pytest.fixture()
def log_path(tmp_path: Any) -> str:
    # Deliberately out of chronological order: the tool must sort by ts.
    records = [
        _record(
            "2031-03-31T12:00:03.000Z",
            "http_request_completed",
            level="WARNING",
            logger="alti.http",
            path="/chat",
            status_code=429,
            elapsed_ms=12.34,
        ),
        _record("2031-03-31T12:00:01.000Z", "chat turn started", event_note="first"),
        _record(
            "2031-03-31T12:00:02.000Z",
            "tool call",
            request_id="req_other",
            otel_trace_id="ffffffffffffffffffffffffffffffff",
        ),
        _record(
            "2031-03-31T12:00:00.000Z",
            "unrelated line",
            request_id="req_other",
            otel_trace_id="aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        ),
    ]
    path = tmp_path / "server.log"
    path.write_text("\n".join(json.dumps(r) for r in records) + "\n", encoding="utf-8")
    return str(path)


class _FakeResponse:
    def __init__(self, payload: dict[str, Any]) -> None:
        self._body = json.dumps(payload).encode("utf-8")

    def read(self) -> bytes:
        return self._body

    def __enter__(self) -> "_FakeResponse":
        return self

    def __exit__(self, *_: Any) -> bool:
        return False


def _jaeger_payload() -> dict[str, Any]:
    return {
        "data": [
            {
                "traceID": TRACE_ID,
                "processes": {
                    "p1": {"serviceName": "quellbrook-chat"},
                    "p2": {"serviceName": "quellbrook-toolbox"},
                },
                "spans": [
                    {
                        "spanID": "root1",
                        "processID": "p1",
                        "operationName": "POST /chat",
                        "startTime": 100,
                        "duration": 250000,  # 250 ms
                        "tags": [{"key": "http.status_code", "value": 200}],
                        "references": [],
                    },
                    {
                        "spanID": "child1",
                        "processID": "p2",
                        "operationName": "POST /altpay/send_email",
                        "startTime": 110,
                        "duration": 50000,  # 50 ms
                        "tags": [{"key": "error", "value": True}],
                        "references": [{"refType": "CHILD_OF", "spanID": "root1", "traceID": TRACE_ID}],
                    },
                ],
            }
        ]
    }


# -----------------------------------------------------------------------------------------------------------
# id classification + local log parsing
# -----------------------------------------------------------------------------------------------------------
def test_classify_id() -> None:
    assert tl.classify_id(TRACE_ID) == "trace"
    assert tl.classify_id(TRACE_ID.upper()) == "trace"
    assert tl.classify_id(REQUEST_ID) == "request"
    assert tl.classify_id("client-tab-42") == "request"


def test_read_records_skips_malformed_and_missing(tmp_path: Any) -> None:
    path = tmp_path / "mixed.log"
    path.write_text('{"event": "ok"}\nnot json\n\n{"event": "also ok"}\n', encoding="utf-8")
    records = tl.read_records(path)
    assert [r["event"] for r in records] == ["ok", "also ok"]
    assert tl.read_records(tmp_path / "absent.log") == []


def test_filter_by_request_id_is_chronological(log_path: str) -> None:
    matched = tl.filter_local(tl.read_records(log_path), REQUEST_ID)
    assert [r["event"] for r in matched] == ["chat turn started", "http_request_completed"]


def test_filter_by_trace_id(log_path: str) -> None:
    matched = tl.filter_local(tl.read_records(log_path), TRACE_ID)
    assert len(matched) == 2
    assert {r["event"] for r in matched} == {"chat turn started", "http_request_completed"}


def test_summarize_local_contains_expected_columns(log_path: str) -> None:
    text = tl.summarize_local(tl.filter_local(tl.read_records(log_path), REQUEST_ID))
    lines = text.splitlines()
    assert len(lines) == 2
    assert "12:00:01.000" in lines[0] and "chat turn started" in lines[0]
    assert "WARNING" in lines[-1] and "alti.http" in lines[-1]
    assert "path=/chat" in lines[-1] and "status_code=429" in lines[-1] and "elapsed_ms=12.34" in lines[-1]


def test_summarize_local_is_capped() -> None:
    records = [_record(f"2031-01-01T00:00:{i:02d}.000Z", f"event {i}") for i in range(100)]
    lines = tl.summarize_local(records).splitlines()
    assert len(lines) <= 40
    assert "more" in lines[-1]


# -----------------------------------------------------------------------------------------------------------
# CLI: local mode
# -----------------------------------------------------------------------------------------------------------
def test_main_local_prints_summary(log_path: str, capsys: Any) -> None:
    assert tl.main([REQUEST_ID, "--log", log_path]) == 0
    out = capsys.readouterr().out
    assert "chat turn started" in out and "http_request_completed" in out
    assert len(out.splitlines()) <= 40


def test_main_local_json(log_path: str, capsys: Any) -> None:
    assert tl.main([TRACE_ID, "--log", log_path, "--json"]) == 0
    result = json.loads(capsys.readouterr().out)
    assert result["mode"] == "local"
    assert result["id_type"] == "trace"
    assert result["count"] == 2
    assert all(r["otel_trace_id"] == TRACE_ID for r in result["records"])


def test_main_local_not_found_exits_one(log_path: str, capsys: Any) -> None:
    assert tl.main(["req_does_not_exist", "--log", log_path]) == 1
    assert "no log records" in capsys.readouterr().err


def test_main_local_not_found_json_still_emits(capsys: Any) -> None:
    assert tl.main(["req_none", "--log", "/nonexistent.log", "--json"]) == 1
    assert json.loads(capsys.readouterr().out)["count"] == 0


# -----------------------------------------------------------------------------------------------------------
# parse + render Jaeger spans
# -----------------------------------------------------------------------------------------------------------
def test_parse_jaeger_spans() -> None:
    spans = tl.parse_jaeger_spans(_jaeger_payload())
    assert len(spans) == 2
    root, child = spans
    assert root["service"] == "quellbrook-chat" and root["operation"] == "POST /chat"
    assert root["duration_ms"] == 250.0 and root["parent_id"] is None and not root["error"]
    assert child["service"] == "quellbrook-toolbox"
    assert child["duration_ms"] == 50.0 and child["parent_id"] == "root1" and child["error"]


def test_span_tree_indentation_and_error_flag() -> None:
    text = tl.span_tree(tl.parse_jaeger_spans(_jaeger_payload()))
    lines = text.splitlines()
    assert len(lines) == 2
    assert lines[0].startswith("quellbrook-chat / POST /chat") and "250.00ms" in lines[0]
    assert lines[1].startswith("  quellbrook-toolbox / POST /altpay/send_email")
    assert "50.00ms" in lines[1] and "[ERROR]" in lines[1]


def test_span_tree_handles_missing_parent_as_root() -> None:
    spans = tl.parse_jaeger_spans(
        {
            "data": [
                {
                    "processes": {"p": {"serviceName": "svc"}},
                    "spans": [
                        {
                            "spanID": "orphan",
                            "processID": "p",
                            "operationName": "op",
                            "duration": 1000,
                            "references": [{"refType": "CHILD_OF", "spanID": "missing"}],
                        }
                    ],
                }
            ]
        }
    )
    assert spans[0]["parent_id"] not in {s["span_id"] for s in spans}
    assert tl.span_tree(spans).splitlines() == ["svc / op  1.00ms"]


def test_span_tree_is_capped() -> None:
    spans = [
        {
            "span_id": str(i),
            "parent_id": None,
            "service": "svc",
            "operation": f"op{i}",
            "duration_ms": 1.0,
            "error": False,
        }
        for i in range(100)
    ]
    assert len(tl.span_tree(spans).splitlines()) <= 40


# -----------------------------------------------------------------------------------------------------------
# CLI: Jaeger mode (monkeypatched urlopen, no network)
# -----------------------------------------------------------------------------------------------------------
def test_main_jaeger_tree(monkeypatch: Any, capsys: Any) -> None:
    seen: dict[str, str] = {}

    def fake_urlopen(request: Any, timeout: float = 5.0) -> _FakeResponse:
        seen["url"] = request.full_url
        return _FakeResponse(_jaeger_payload())

    monkeypatch.setattr(tl.urllib.request, "urlopen", fake_urlopen)
    assert tl.main([TRACE_ID, "--jaeger", "http://jaeger:16686"]) == 0
    out = capsys.readouterr().out
    assert seen["url"] == f"http://jaeger:16686/api/traces/{TRACE_ID}"
    assert "quellbrook-chat / POST /chat" in out
    assert "[ERROR]" in out


def test_main_jaeger_json_uses_env(monkeypatch: Any, capsys: Any) -> None:
    monkeypatch.setenv("JAEGER_QUERY_URL", "http://jaeger-env:16686")
    seen: dict[str, str] = {}

    def fake_urlopen(request: Any, timeout: float = 5.0) -> _FakeResponse:
        seen["url"] = request.full_url
        return _FakeResponse(_jaeger_payload())

    monkeypatch.setattr(tl.urllib.request, "urlopen", fake_urlopen)
    assert tl.main([TRACE_ID, "--jaeger", "--json"]) == 0
    assert seen["url"].startswith("http://jaeger-env:16686/api/traces/")
    result = json.loads(capsys.readouterr().out)
    assert result["mode"] == "jaeger" and result["count"] == 2
    assert result["spans"][1]["error"] is True


def test_main_jaeger_empty_exits_one(monkeypatch: Any, capsys: Any) -> None:
    monkeypatch.setattr(
        tl.urllib.request,
        "urlopen",
        lambda *_a, **_k: _FakeResponse({"data": []}),
    )
    assert tl.main([TRACE_ID, "--jaeger", "http://jaeger:16686"]) == 1
    assert "no spans" in capsys.readouterr().err


def test_main_jaeger_rejects_request_id(monkeypatch: Any, capsys: Any) -> None:
    monkeypatch.setattr(tl.urllib.request, "urlopen", lambda *_a, **_k: _FakeResponse({}))
    assert tl.main([REQUEST_ID, "--jaeger", "http://jaeger:16686"]) == 2
    assert "trace id" in capsys.readouterr().err
