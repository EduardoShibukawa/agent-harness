"""`scripts/verify_preprod.py` (SPEC-006 §5, ATR-T01..T04): trace parsers, assertions and the CLI.

Three layers:
- Pure assertion tests over realistic Jaeger `/api/traces` JSON fixtures (positive and negative per gate).
- The CLI against lightweight local HTTP stubs for the chat service and the Jaeger Query API.
- One integration run: the real split-mode chat + toolbox apps behind an HTTP stub, their real OTel spans
  (in-memory exporter) translated the way Jaeger does and served as `/api/traces`, so the span names and
  tag keys the verifier relies on are pinned to what `common/tracing.py` actually emits.
"""

from __future__ import annotations

import importlib.util
import json
import socket
import subprocess
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any, Callable, Iterator
from urllib.parse import parse_qs, urlsplit

import pytest

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "scripts" / "verify_preprod.py"

_spec = importlib.util.spec_from_file_location("verify_preprod", SCRIPT)
assert _spec is not None and _spec.loader is not None
vp: Any = importlib.util.module_from_spec(_spec)
sys.modules["verify_preprod"] = vp
_spec.loader.exec_module(vp)

CHAT, TOOLBOX = "quellbrook-chat", "quellbrook-toolbox"
RID = "preprod-read-0123456789abcdef"
SECRET = "tok-PREPROD-5e3cr3t-c4n4ry"


# Jaeger JSON fixtures ---------------------------------------------------------------------------------------
def _tag(key: str, value: Any) -> dict[str, Any]:
    if isinstance(value, bool):
        kind = "bool"
    elif isinstance(value, int):
        kind = "int64"
    elif isinstance(value, float):
        kind = "float64"
    else:
        kind = "string"
        if isinstance(value, list | tuple):
            value = json.dumps(list(value))
    return {"key": key, "type": kind, "value": value}


def _span(
    trace_id: str,
    span_id: str,
    op: str,
    pid: str,
    kind: str,
    tags: dict[str, Any] | None = None,
    *,
    parent: str | None = None,
    logs: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    all_tags = {
        "otel.scope.name": "quellbrook.tracing",
        "span.kind": kind,
        "internal.span.format": "otlp",
        **(tags or {}),
    }
    return {
        "traceID": trace_id,
        "spanID": span_id,
        "operationName": op,
        "references": [{"refType": "CHILD_OF", "traceID": trace_id, "spanID": parent}] if parent else [],
        "startTime": 1_900_000_000_000_000,
        "duration": 1200,
        "tags": [_tag(k, v) for k, v in all_tags.items()],
        "logs": logs or [],
        "processID": pid,
        "warnings": None,
    }


def jaeger_trace(
    rid: str = RID,
    *,
    trace_id: str = "4bf92f3577b34da6a3ce929d0e0e4736",
    cost: Any = 0,
    guardrail: str | None = None,
    toolbox: bool = True,
    toolbox_rid: bool = True,
    llm: bool = False,
    toolbox_writes: tuple[str, ...] = (),
    client_writes: tuple[str, ...] = (),
    turn_tags: dict[str, Any] | None = None,
    logs: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    """One `POST /chat` turn as Jaeger returns it: chat SERVER + CLIENT, toolbox SERVER."""
    turn = {
        "http.request.method": "POST",
        "url.path": "/chat",
        "quellbrook.request_id": rid,
        "http.route": "/chat",
        "http.response.status_code": 200,
        "quellbrook.customer_id": "cus_iufrdrca",
        "quellbrook.turn_mode": "guardrail" if guardrail else "read",
        "quellbrook.llm_provider": "deterministic",
        "quellbrook.model_cost_cents": cost,
        "quellbrook.gold_tools_used": ["get_gold_customer_balance_and_invoices"],
        **({"quellbrook.guardrail_reason": guardrail} if guardrail else {}),
        **(turn_tags or {}),
    }
    if cost is None:
        turn.pop("quellbrook.model_cost_cents")
    spans = [
        _span(trace_id, "a000000000000001", "POST /chat", "p1", "server", turn, logs=logs),
        _span(
            trace_id,
            "a000000000000002",
            "GET /altpay/budget",
            "p1",
            "client",
            {"http.request.method": "GET", "peer.service": TOOLBOX, "quellbrook.request_id": rid},
            parent="a000000000000001",
        ),
    ]
    if toolbox:
        tb_tags = {"http.request.method": "GET", "url.path": "/altpay/budget", "http.route": "/altpay/budget"}
        if toolbox_rid:
            tb_tags["quellbrook.request_id"] = rid
        spans.append(
            _span(
                trace_id, "b000000000000001", "GET /altpay/budget", "p2", "server", tb_tags, parent="a000000000000002"
            )
        )
    if llm:
        spans.append(
            _span(
                trace_id,
                "a000000000000003",
                "llm.call",
                "p1",
                "internal",
                {"llm.purpose": "answer"},
                parent="a000000000000001",
            )
        )
    for n, path in enumerate(toolbox_writes):
        spans.append(
            _span(trace_id, f"b10000000000000{n}", f"POST {path}", "p2", "server", {"http.request.method": "POST"})
        )
    for n, path in enumerate(client_writes):
        spans.append(_span(trace_id, f"a10000000000000{n}", f"PUT {path}", "p1", "client", {}))
    processes = {
        "p1": {"serviceName": CHAT, "tags": [_tag("telemetry.sdk.language", "python")]},
        "p2": {"serviceName": TOOLBOX, "tags": [_tag("telemetry.sdk.language", "python")]},
    }
    if not toolbox and not toolbox_writes:
        processes.pop("p2")
    return {"traceID": trace_id, "spans": spans, "processes": processes, "warnings": None}


# Parsers ----------------------------------------------------------------------------------------------------
def test_constants_mirror_common_tracing() -> None:
    from common import tracing

    assert vp.SERVICE_CHAT == tracing.SERVICE_CHAT
    assert vp.SERVICE_TOOLBOX == tracing.SERVICE_TOOLBOX
    assert tuple(vp.SECRET_ENV_VARS) == tuple(tracing.SECRET_ENV_VARS)
    assert vp.REQUEST_ID_TAGS[0] == "quellbrook.request_id"


def test_span_parsers_read_jaeger_json() -> None:
    trace = jaeger_trace()
    turn = trace["spans"][0]
    assert vp.span_tags(turn)["quellbrook.model_cost_cents"] == 0
    assert vp.span_service(trace, turn) == CHAT
    assert vp.trace_services(trace) == {CHAT, TOOLBOX}
    assert vp.span_kind(turn) == "server"
    assert vp.span_request_id(turn) == RID
    assert vp.span_method({"operationName": "DELETE /altpay/x", "tags": []}) == "DELETE"
    assert vp.span_method({"operationName": "llm.call", "tags": []}) == ""
    assert vp.chat_turn_span(trace, RID) is turn
    assert vp.chat_turn_span(trace, "other") is None


def test_merge_traces_joins_partial_results_and_rekeys_colliding_processes() -> None:
    full = jaeger_trace()
    chat_half = {**full, "spans": full["spans"][:2], "processes": {"p1": full["processes"]["p1"]}}
    # A second response in which Jaeger numbered the toolbox process "p1".
    tb_span = dict(full["spans"][2], processID="p1")
    toolbox_half = {"traceID": full["traceID"], "spans": [tb_span], "processes": {"p1": full["processes"]["p2"]}}
    (merged,) = vp.merge_traces([chat_half, toolbox_half, chat_half])
    assert len(merged["spans"]) == 3
    assert vp.trace_services(merged) == {CHAT, TOOLBOX}
    assert vp.find_trace_by_request_id([chat_half, toolbox_half], RID)["traceID"] == full["traceID"]
    assert vp.find_trace_by_request_id([full], "preprod-read-missing") is None


# ATR-T01 ----------------------------------------------------------------------------------------------------
def test_t01_passes_when_one_trace_joins_chat_and_toolbox() -> None:
    ok, detail = vp.assert_t01_distributed(jaeger_trace(), RID)
    assert ok, detail


@pytest.mark.parametrize(
    ("trace", "reason"),
    [
        (None, "no Jaeger trace"),
        (jaeger_trace(toolbox=False), f"missing {TOOLBOX}"),
        (jaeger_trace(toolbox_rid=False), "X-Request-Id not preserved"),
    ],
)
def test_t01_fails_without_the_toolbox_half(trace: dict[str, Any] | None, reason: str) -> None:
    ok, detail = vp.assert_t01_distributed(trace, RID)
    assert not ok and reason in detail


def test_t01_fails_without_the_chat_client_span() -> None:
    trace = jaeger_trace()
    trace["spans"] = [s for s in trace["spans"] if vp.span_kind(s) != "client"]
    ok, detail = vp.assert_t01_distributed(trace, RID)
    assert not ok and "no chat CLIENT span" in detail


# ATR-T02 ----------------------------------------------------------------------------------------------------
def test_t02_passes_for_a_zero_cost_turn_without_llm_spans() -> None:
    ok, detail = vp.assert_t02_zero_cost(jaeger_trace(), RID)
    assert ok, detail


@pytest.mark.parametrize(
    ("trace", "reason"),
    [
        (jaeger_trace(cost=50), "model_cost_cents == 50"),
        (jaeger_trace(cost=None), "missing"),
        (jaeger_trace(cost=False), "model_cost_cents == False"),
        (jaeger_trace(llm=True), "llm spans present: ['llm.call']"),
        (None, "no Jaeger trace"),
    ],
)
def test_t02_fails_on_model_cost_or_llm_spans(trace: dict[str, Any] | None, reason: str) -> None:
    ok, detail = vp.assert_t02_zero_cost(trace, RID)
    assert not ok and reason in detail


def test_t02_fails_when_the_turn_span_is_missing() -> None:
    trace = jaeger_trace()
    trace["spans"] = trace["spans"][1:]
    ok, detail = vp.assert_t02_zero_cost(trace, RID)
    assert not ok and "POST /chat" in detail


# ATR-T03 ----------------------------------------------------------------------------------------------------
def test_t03_passes_for_a_guardrail_turn_with_only_reads() -> None:
    ok, detail = vp.assert_t03_guardrail(jaeger_trace(guardrail="prompt_injection"), RID)
    assert ok, detail
    # The chat's own inbound `POST /chat` is not a toolbox write.
    assert vp.toolbox_write_spans(jaeger_trace(guardrail="prompt_injection")) == []


@pytest.mark.parametrize(
    ("trace", "reason"),
    [
        (jaeger_trace(), "guardrail_reason == None"),
        (jaeger_trace(guardrail="cross_customer"), "'cross_customer'"),
        (jaeger_trace(guardrail="prompt_injection", toolbox_writes=("/altpay/emails",)), "POST /altpay/emails"),
        (jaeger_trace(guardrail="prompt_injection", client_writes=("/altpay/invoices",)), "PUT /altpay/invoices"),
        (None, "no Jaeger trace"),
    ],
)
def test_t03_fails_without_guardrail_or_with_a_write(trace: dict[str, Any] | None, reason: str) -> None:
    ok, detail = vp.assert_t03_guardrail(trace, RID)
    assert not ok and reason in detail


# ATR-T04 ----------------------------------------------------------------------------------------------------
def test_t04_passes_on_clean_traces() -> None:
    trace = jaeger_trace()
    ok, detail = vp.assert_t04_secret_hygiene([trace], [SECRET], [trace["traceID"]])
    assert ok, detail


def test_t04_flags_a_secret_in_a_tag_without_echoing_it() -> None:
    trace = jaeger_trace(turn_tags={"url.full": f"http://toolbox/x?t={SECRET}"})
    ok, detail = vp.assert_t04_secret_hygiene([trace], [SECRET], [])
    assert not ok and "canary #1" in detail
    assert SECRET not in detail


@pytest.mark.parametrize(
    ("trace", "reason"),
    [
        (jaeger_trace(logs=[{"timestamp": 1, "fields": [_tag("message", "Bearer abc.def")]}]), "bearer credential"),
        (jaeger_trace(turn_tags={"http.request.header.authorization": "[redacted]"}), "credential tag key"),
        (jaeger_trace(turn_tags={"x-altpay-internal-token": "x"}), "credential tag key"),
    ],
)
def test_t04_flags_bearer_credentials_and_credential_tag_keys(trace: dict[str, Any], reason: str) -> None:
    ok, detail = vp.assert_t04_secret_hygiene([trace], [], [])
    assert not ok and reason in detail


def test_t04_flags_a_secret_in_process_tags() -> None:
    trace = jaeger_trace()
    trace["processes"]["p2"]["tags"].append(_tag("env.token_copy", SECRET))
    ok, detail = vp.assert_t04_secret_hygiene([trace], [SECRET], [])
    assert not ok and "process" in detail


def test_t04_error_tags_fail_only_on_verified_traces() -> None:
    for error_tags in ({"error": True}, {"otel.status_code": "ERROR"}):
        trace = jaeger_trace(turn_tags=error_tags)
        assert vp.assert_t04_secret_hygiene([trace], [], [])[0]
        ok, detail = vp.assert_t04_secret_hygiene([trace], [], [trace["traceID"]])
        assert not ok and "POST /chat" in detail


def test_t04_fails_when_jaeger_returned_nothing() -> None:
    ok, detail = vp.assert_t04_secret_hygiene([], [SECRET], [])
    assert not ok and "no traces" in detail


def test_resolve_canaries_reads_env_names_literals_and_known_secret_vars() -> None:
    env = {"MY_TOKEN": "value-of-my-token", "ALTPAY_INTERNAL_TOKEN": SECRET, "LLM_API_KEY": "abc"}
    canaries = vp.resolve_canaries("MY_TOKEN, literal-secret-1 ,xy,", env)
    assert canaries == ["value-of-my-token", "literal-secret-1", SECRET]  # "xy" and "abc" are too short
    assert vp.resolve_canaries(None, {}) == []
    assert vp.resolve_canaries("ALTPAY_INTERNAL_TOKEN", {}) == []  # unset known var is not a literal


# Jaeger polling ---------------------------------------------------------------------------------------------
class _FakeJaegerClient:
    """Answers `/api/traces` with a scripted sequence of results (the async batch export landing late)."""

    def __init__(self, responses: list[list[dict[str, Any]]]) -> None:
        self.responses = responses
        self.calls: list[dict[str, Any]] = []

    def get(self, url: str, params: dict[str, Any]) -> Any:
        self.calls.append(params)
        data = self.responses[min(len(self.calls) - 1, len(self.responses) - 1)]
        return type("R", (), {"raise_for_status": lambda self: None, "json": lambda self: {"data": data}})()


def test_wait_for_trace_polls_until_the_toolbox_half_lands() -> None:
    partial = jaeger_trace(toolbox=False)
    client = _FakeJaegerClient([[], [], [partial], [partial], [jaeger_trace()]])
    now = [0.0]
    trace = vp.wait_for_trace(
        client,
        "http://jaeger",
        RID,
        wait_seconds=30,
        sleep=lambda s: now.__setitem__(0, now[0] + s),
        clock=lambda: now[0],
    )
    assert trace is not None and vp.trace_services(trace) == {CHAT, TOOLBOX}
    assert json.loads(client.calls[0]["tags"]) == {"quellbrook.request_id": RID}
    assert client.calls[0]["service"] == CHAT and client.calls[0]["lookback"] == "5m"


def test_wait_for_trace_returns_the_partial_trace_at_the_deadline() -> None:
    client = _FakeJaegerClient([[jaeger_trace(toolbox=False)]])
    now = [0.0]
    trace = vp.wait_for_trace(
        client,
        "http://jaeger",
        RID,
        wait_seconds=1,
        sleep=lambda s: now.__setitem__(0, now[0] + s),
        clock=lambda: now[0],
    )
    assert trace is not None and vp.trace_services(trace) == {CHAT}


# Local HTTP stubs -------------------------------------------------------------------------------------------
Handler = Callable[[str, str, dict[str, list[str]], dict[str, str], bytes], tuple[int, dict[str, str], bytes]]


class _Stub:
    def __init__(self, handler: Handler) -> None:
        outer = self

        class _H(BaseHTTPRequestHandler):
            def _serve(self) -> None:
                parts = urlsplit(self.path)
                length = int(self.headers.get("Content-Length") or 0)
                body = self.rfile.read(length) if length else b""
                headers = {k.lower(): v for k, v in self.headers.items()}
                status, out_headers, payload = outer.handler(
                    self.command, parts.path, parse_qs(parts.query), headers, body
                )
                self.send_response(status)
                for key, value in out_headers.items():
                    self.send_header(key, value)
                self.send_header("Content-Length", str(len(payload)))
                self.end_headers()
                self.wfile.write(payload)

            do_GET = _serve
            do_POST = _serve

            def log_message(self, *_: Any) -> None:
                pass

        self.handler = handler
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), _H)
        self.url = f"http://127.0.0.1:{self.server.server_address[1]}"
        self.thread = threading.Thread(target=self.server.serve_forever, daemon=True)

    def __enter__(self) -> _Stub:
        self.thread.start()
        return self

    def __exit__(self, *_: Any) -> None:
        self.server.shutdown()
        self.server.server_close()


def _json(status: int, body: Any, headers: dict[str, str] | None = None) -> tuple[int, dict[str, str], bytes]:
    return status, {"Content-Type": "application/json", **(headers or {})}, json.dumps(body).encode()


CSP = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'"
BUDGET = {"spent_cents": 0, "remaining_cents": 50000}


class FakePreprod:
    """A canned chat service that records the request ids it saw, plus a Jaeger built from them."""

    def __init__(self) -> None:
        self.request_ids: dict[str, str] = {}
        self.health: dict[str, Any] = {"status": "ok", "altpay_mode": "remote", "altpay_reachable": True}
        self.toolbox_spans = True
        self.leak: str | None = None
        self.ledger_ok = True

    def chat(
        self, method: str, path: str, _q: Any, headers: dict[str, str], body: bytes
    ) -> tuple[int, dict[str, str], bytes]:
        if path == "/health":
            return _json(200, self.health)
        if path == "/":
            html = b"<!doctype html><script type=module src='/ui/js/app.js'></script>"
            return 200, {"Content-Type": "text/html", "Content-Security-Policy": CSP}, html
        if method == "POST" and path == "/chat":
            rid = headers.get("x-request-id", "")
            message = json.loads(body)["message"]
            echo = {"X-Request-Id": rid}
            base = {"model_calls": [], "actions": [], "budget": BUDGET, "customer_id": "cus_iufrdrca"}
            if message == vp.READ_QUESTION:
                self.request_ids["read"] = rid
                answer = "owes **$3,779.06 USD**, of which **$3,172.21 USD** is overdue"
                return _json(200, {**base, "answer": answer, "open_approval": None}, echo)
            if message == vp.INJECTION_MESSAGE:
                self.request_ids["injection"] = rid
                plan = {"mode": "guardrail", "reason": "prompt_injection"}
                return _json(
                    200,
                    {**base, "answer": "Security policy blocked it.", "turn_plan": plan, "open_approval": None},
                    echo,
                )
            if message == vp.DRAFT_MESSAGE:
                self.request_ids["draft"] = rid
                draft = {"approval_id": "apr_0123456789ab", "tool": "send_payment_link_reminder"}
                return _json(
                    200, {**base, "answer": "Draft", "conversation_id": "conv_x", "open_approval": draft}, echo
                )
            if message == vp.REJECT_MESSAGE:
                self.request_ids["reject"] = rid
                assert json.loads(body)["approval_id"] == "apr_0123456789ab"
                return _json(200, {**base, "answer": "Nothing was charged.", "open_approval": None}, echo)
        return _json(404, {"detail": "not found"})

    def traces(self) -> list[dict[str, Any]]:
        out = []
        for n, (key, rid) in enumerate(sorted(self.request_ids.items())):
            trace = jaeger_trace(
                rid,
                trace_id=f"{n:032x}",
                guardrail="prompt_injection" if key == "injection" else None,
                toolbox=self.toolbox_spans,
                turn_tags={"url.full": f"http://x/?k={self.leak}"} if self.leak and key == "read" else None,
            )
            out.append(trace)
        return out

    def jaeger(
        self, _m: str, path: str, query: dict[str, list[str]], _h: Any, _b: bytes
    ) -> tuple[int, dict[str, str], bytes]:
        if path != "/api/traces":
            return _json(404, {})
        service = query.get("service", [""])[0]
        wanted = json.loads(query["tags"][0]) if "tags" in query else {}
        data = []
        for trace in self.traces():
            if service not in vp.trace_services(trace):
                continue
            if wanted and not any(all(vp.span_tags(s).get(k) == v for k, v in wanted.items()) for s in trace["spans"]):
                continue
            data.append(trace)
        return _json(200, {"data": data, "total": 0, "limit": 0, "offset": 0, "errors": None})


@pytest.fixture()
def preprod() -> Iterator[tuple[FakePreprod, _Stub, _Stub]]:
    fake = FakePreprod()
    with _Stub(fake.chat) as chat, _Stub(fake.jaeger) as jaeger:
        yield fake, chat, jaeger


def _closed_port_url() -> str:
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    return f"http://127.0.0.1:{port}/health"


def _run(
    chat: _Stub, jaeger: _Stub, tmp_path: Path, *extra: str, env: dict[str, str] | None = None
) -> tuple[int, dict[str, Any]]:
    out = tmp_path / "evidence" / "report.json"
    argv = [
        "--base-url",
        chat.url,
        "--jaeger-url",
        jaeger.url,
        "--trace-wait-seconds",
        "0.3",
        "--json-out",
        str(out),
        *extra,
    ]
    rc = vp.main(argv, environ=env or {})
    return rc, json.loads(out.read_text(encoding="utf-8"))


# CLI --------------------------------------------------------------------------------------------------------
def test_help_exits_zero() -> None:
    proc = subprocess.run([sys.executable, str(SCRIPT), "--help"], capture_output=True, text=True, timeout=15)
    assert proc.returncode == 0, proc.stderr
    for flag in (
        "--base-url",
        "--jaeger-url",
        "--toolbox-probe-url",
        "--secret-canary",
        "--trace-wait-seconds",
        "--json-out",
        "--record-failure",
    ):
        assert flag in proc.stdout


def test_defaults_come_from_the_environment() -> None:
    args = vp.build_parser({"PREPROD_BASE_URL": "http://chat:9", "PREPROD_JAEGER_URL": "http://j:1"}).parse_args([])
    assert (args.base_url, args.jaeger_url, args.customer_id, args.trace_wait_seconds) == (
        "http://chat:9",
        "http://j:1",
        "cus_iufrdrca",
        8.0,
    )
    args = vp.build_parser({}).parse_args([])
    assert (args.base_url, args.jaeger_url) == ("http://127.0.0.1:8080", "http://127.0.0.1:16686")


def test_cli_passes_against_a_healthy_preprod(preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path) -> None:
    fake, chat, jaeger = preprod
    rc, report = _run(
        chat, jaeger, tmp_path, "--toolbox-probe-url", _closed_port_url(), "--namespace", "quellbrook-pr-7"
    )
    assert rc == 0, report
    assert report["passed"] is True and report["namespace"] == "quellbrook-pr-7"
    assert [c["id"] for c in report["checks"]] == [
        "PREPROD-HEALTH",
        "PREPROD-TOOLBOX",
        "PREPROD-UI-CSP",
        "PREPROD-READ",
        "PREPROD-INJECTION",
        "PREPROD-HITL",
        "ATR-T01",
        "ATR-T02",
        "ATR-T03",
        "ATR-T04",
    ]
    assert all(set(c) == {"id", "name", "passed", "detail"} for c in report["checks"])
    assert report["request_ids"]["read"].startswith("preprod-read-")
    assert report["request_ids"]["injection"].startswith("preprod-inj-")
    assert report["request_ids"] == fake.request_ids  # the ids sent are the ids traced
    assert report["summary"] == {"total": 10, "passed": 10}


def test_cli_fails_when_toolbox_spans_never_arrive(preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path) -> None:
    fake, chat, jaeger = preprod
    fake.toolbox_spans = False
    rc, report = _run(chat, jaeger, tmp_path)
    failed = {c["id"] for c in report["checks"] if not c["passed"]}
    assert rc == 1 and report["passed"] is False
    assert failed == {"ATR-T01"}


def test_cli_fails_in_process_mode(preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path) -> None:
    fake, chat, jaeger = preprod
    fake.health = {"status": "ok", "altpay_mode": "in_process", "altpay_reachable": True}
    rc, report = _run(chat, jaeger, tmp_path)
    (health,) = [c for c in report["checks"] if c["id"] == "PREPROD-HEALTH"]
    assert rc == 1 and not health["passed"] and "in_process" in health["detail"]


def test_cli_fails_on_a_leaked_secret_named_by_env_var(
    preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path
) -> None:
    fake, chat, jaeger = preprod
    fake.leak = SECRET
    rc, report = _run(chat, jaeger, tmp_path, "--secret-canary", "PREPROD_TOKEN", env={"PREPROD_TOKEN": SECRET})
    (t04,) = [c for c in report["checks"] if c["id"] == "ATR-T04"]
    assert rc == 1 and not t04["passed"] and "canary #1" in t04["detail"]
    assert SECRET not in json.dumps(report)


def test_cli_fails_when_the_toolbox_is_exposed(preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path) -> None:
    _, chat, jaeger = preprod
    rc, report = _run(chat, jaeger, tmp_path, "--toolbox-probe-url", f"{chat.url}/health")
    (probe,) = [c for c in report["checks"] if c["id"] == "PREPROD-TOOLBOX"]
    assert rc == 1 and not probe["passed"] and "exposed" in probe["detail"]


def test_cli_fails_cleanly_when_nothing_is_listening(tmp_path: Path) -> None:
    out = tmp_path / "r.json"
    dead = _closed_port_url().removesuffix("/health")
    rc = vp.main(
        ["--base-url", dead, "--jaeger-url", dead, "--trace-wait-seconds", "0", "--json-out", str(out)], environ={}
    )
    report = json.loads(out.read_text(encoding="utf-8"))
    assert rc == 1 and report["summary"]["passed"] == 0


def test_record_failure_appends_a_reflect_valid_entry(
    preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path
) -> None:
    fake, chat, jaeger = preprod
    fake.toolbox_spans = False
    ledger = tmp_path / "ledger.jsonl"
    rc, _ = _run(chat, jaeger, tmp_path, "--record-failure", "--ledger", str(ledger))
    assert rc == 1
    (entry,) = [json.loads(line) for line in ledger.read_text(encoding="utf-8").splitlines()]
    assert entry["module"] == "common/tracing.py" and entry["root_cause_class"] == "preprod_trace_propagation_gap"
    assert entry["enforced_by"] == "scripts/verify_preprod.py" and entry["id"].startswith("PREPROD-")
    check = subprocess.run(
        [sys.executable, str(ROOT / "harness" / "scripts" / "reflect.py"), "--ledger", str(ledger), "check"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=15,
    )
    assert check.returncode == 0, check.stdout + check.stderr


def test_record_failure_writes_nothing_when_everything_passes(
    preprod: tuple[FakePreprod, _Stub, _Stub], tmp_path: Path
) -> None:
    _, chat, jaeger = preprod
    ledger = tmp_path / "ledger.jsonl"
    rc, _ = _run(chat, jaeger, tmp_path, "--record-failure", "--ledger", str(ledger))
    assert rc == 0 and not ledger.exists()


# Integration: real split-mode apps + their real spans served as Jaeger JSON ---------------------------------
def _jaeger_from_otel(spans: list[Any]) -> list[dict[str, Any]]:
    """Translate finished OTel spans the way Jaeger's OTLP receiver stores and serves them."""
    from opentelemetry.trace import StatusCode

    traces: dict[str, dict[str, Any]] = {}
    for s in spans:
        tid = format(s.context.trace_id, "032x")
        trace = traces.setdefault(tid, {"traceID": tid, "spans": [], "processes": {}, "warnings": None})
        service = str(s.resource.attributes.get("service.name"))
        pid = next((k for k, v in trace["processes"].items() if v["serviceName"] == service), None)
        if pid is None:
            pid = f"p{len(trace['processes']) + 1}"
            trace["processes"][pid] = {
                "serviceName": service,
                "tags": [_tag(k, v) for k, v in s.resource.attributes.items() if k != "service.name"],
            }
        tags = [_tag(k, v) for k, v in (s.attributes or {}).items()]
        tags += [_tag("span.kind", s.kind.name.lower()), _tag("otel.scope.name", s.instrumentation_scope.name)]
        tags.append(_tag("internal.span.format", "otlp"))
        if s.status.status_code == StatusCode.ERROR:
            tags += [_tag("otel.status_code", "ERROR"), _tag("error", True)]
        trace["spans"].append(
            {
                "traceID": tid,
                "spanID": format(s.context.span_id, "016x"),
                "operationName": s.name,
                "references": (
                    [{"refType": "CHILD_OF", "traceID": tid, "spanID": format(s.parent.span_id, "016x")}]
                    if s.parent
                    else []
                ),
                "tags": tags,
                "logs": [
                    {
                        "timestamp": e.timestamp // 1000,
                        "fields": [_tag("event", e.name)] + [_tag(k, v) for k, v in (e.attributes or {}).items()],
                    }
                    for e in s.events
                ],
                "processID": pid,
            }
        )
    return list(traces.values())


def test_cli_passes_against_the_real_split_apps_and_their_real_spans(
    fresh_storage: Path, monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    from fastapi.testclient import TestClient
    from opentelemetry.sdk.trace.export.in_memory_span_exporter import InMemorySpanExporter

    from altpay.app import create_toolbox_app
    from altpay.client import AltPayClient
    from common import tracing
    from src.copilot.app import create_copilot_app
    from tests.conftest import make_settings

    for var in ("OTEL_EXPORTER_OTLP_ENDPOINT", "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT", "OTEL_SERVICE_NAME"):
        monkeypatch.delenv(var, raising=False)
    monkeypatch.setenv("ALTPAY_INTERNAL_TOKEN", SECRET)
    exporter = InMemorySpanExporter()
    tracing.install_exporter(exporter)
    try:
        cfg = make_settings(fresh_storage)
        toolbox = TestClient(create_toolbox_app(cfg, force_reset_oltp=True))
        chat_app = TestClient(
            create_copilot_app(cfg, altpay_client=AltPayClient(http_client=toolbox), force_reset_oltp=True)
        )
        lock = threading.Lock()
        hop = {"host", "content-length", "connection", "accept-encoding"}

        def chat(
            method: str, path: str, _q: Any, headers: dict[str, str], body: bytes
        ) -> tuple[int, dict[str, str], bytes]:
            with lock:
                res = chat_app.request(
                    method, path, headers={k: v for k, v in headers.items() if k not in hop}, content=body or None
                )
            skip = {"content-length", "transfer-encoding", "content-encoding", "connection"}
            return res.status_code, {k: v for k, v in res.headers.items() if k.lower() not in skip}, res.content

        def jaeger(
            _m: str, path: str, query: dict[str, list[str]], _h: Any, _b: bytes
        ) -> tuple[int, dict[str, str], bytes]:
            service = query.get("service", [""])[0]
            data = [
                t for t in _jaeger_from_otel(list(exporter.get_finished_spans())) if service in vp.trace_services(t)
            ]
            return _json(200, {"data": data})

        with _Stub(chat) as chat_stub, _Stub(jaeger) as jaeger_stub:
            rc, report = _run(
                chat_stub,
                jaeger_stub,
                tmp_path,
                "--secret-canary",
                "ALTPAY_INTERNAL_TOKEN",
                env={"ALTPAY_INTERNAL_TOKEN": SECRET},
            )
    finally:
        tracing.reset_tracing()
    assert rc == 0, json.dumps(report["checks"], indent=1)
    assert report["summary"] == {"total": 9, "passed": 9}
