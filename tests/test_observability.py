"""Tests for structured logging, request correlation, metrics, and LLM/Jev observability."""

from __future__ import annotations

import json
import logging
from pathlib import Path

import httpx
from fastapi.testclient import TestClient

from tests.conftest import link_shared_gold
from src.config import Settings
from src.copilot.app import create_copilot_app
from src.copilot.jev import JevClient
from src.copilot.llm_client import LLMClient
from src.observability import JsonFormatter, metrics, observability_scope


def _make_settings(tmp_path: Path, **overrides) -> Settings:
    base = Settings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=120,
        data_dir=Path(__file__).resolve().parent.parent / "data",
        storage_dir=tmp_path / ".storage",
    )
    for k, v in overrides.items():
        setattr(base, k, v) if not hasattr(Settings, "__dataclass_fields__") else None
    if overrides:
        from dataclasses import replace

        base = replace(base, **overrides)
    return base


def test_json_formatter_includes_correlation_context() -> None:
    fmt = JsonFormatter()
    with observability_scope(request_id="req_abc123", customer_id="cus_iufrdrca", conversation_id="conv_1"):
        record = logging.LogRecord(
            name="alti.agent",
            level=logging.INFO,
            pathname=__file__,
            lineno=1,
            msg="chat_turn_completed",
            args=(),
            exc_info=None,
        )
        record.fields = {"llm_provider": "deterministic", "elapsed_ms": 12}
        parsed = json.loads(fmt.format(record))

    assert parsed["event"] == "chat_turn_completed"
    assert parsed["request_id"] == "req_abc123"
    assert parsed["customer_id"] == "cus_iufrdrca"
    assert parsed["conversation_id"] == "conv_1"
    assert parsed["llm_provider"] == "deterministic"
    assert parsed["elapsed_ms"] == 12


def test_chat_and_metrics_endpoint_observability(tmp_path: Path) -> None:
    metrics.reset()
    cfg = _make_settings(tmp_path)
    link_shared_gold(cfg.storage_dir)
    app = create_copilot_app(cfg, force_reset_oltp=True)
    client = TestClient(app)

    res = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca", "X-Request-Id": "req_trace_test"},
        json={"message": "What do they owe right now?"},
    )
    assert res.status_code == 200
    assert res.headers.get("X-Request-Id") == "req_trace_test"
    body = res.json()
    assert body["trace_id"] == "req_trace_test"
    assert "stage_timings_ms" in body
    assert body["stage_timings_ms"]["total_ms"] >= 0

    m = client.get("/metrics")
    assert m.status_code == 200
    snap = m.json()
    assert snap["counters"]["chat_turns_total{llm_provider=deterministic,outcome=ok}"] == 1
    assert "chat_turn_ms" in snap["latencies_ms"]
    assert "chat_retrieve_ms" in snap["latencies_ms"]

    h = client.get("/health").json()
    assert h["langfuse_configured"] is False


def test_metrics_exclude_probes_unmatched_and_report_percentiles(tmp_path: Path) -> None:
    """`/health`, `/metrics` and unmatched 404s never pollute the request counters; static UI assets
    land in one bounded `static` bucket; latencies carry p50/p95."""
    metrics.reset()
    cfg = _make_settings(tmp_path)
    link_shared_gold(cfg.storage_dir)
    app = create_copilot_app(cfg, force_reset_oltp=True)
    client = TestClient(app)

    client.get("/health")
    client.get("/metrics")
    client.get("/does-not-exist")  # unmatched 404
    assert client.get("/ui/js/components/system.js").status_code == 200  # mounted StaticFiles asset
    client.post("/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": "What do they owe?"})

    snap = client.get("/metrics").json()
    request_counters = {k for k in snap["counters"] if k.startswith("http_requests_total")}
    assert "http_requests_total{method=GET,path=/health,status=200}" not in request_counters
    assert "http_requests_total{method=GET,path=/metrics,status=200}" not in request_counters
    assert not any("path=unmatched" in k for k in request_counters)
    assert "http_requests_total{method=POST,path=/chat,status=200}" in request_counters
    # Static assets are counted under one fixed label, never per file path.
    assert "http_requests_total{method=GET,path=static,status=200}" in request_counters
    assert not any("/ui/" in k for k in request_counters)

    latency = snap["latencies_ms"]["http_request_ms"]
    assert latency["count"] == 2  # the static asset + the real /chat request
    assert latency["p50_ms"] <= latency["p95_ms"]


def test_llm_client_logs_fallback_and_records_metrics(tmp_path: Path, caplog) -> None:
    metrics.reset()
    cfg = _make_settings(
        tmp_path,
        llm_mode="auto",
        llm_api_key="test-key",
        llm_base_url="https://api.openai.com/v1",
    )
    client = LLMClient(cfg)

    def boom(**_kwargs):
        raise RuntimeError("simulated network timeout")

    client._call_openai = boom  # type: ignore[method-assign]

    with caplog.at_level(logging.WARNING, logger="alti.llm_client"):
        call = client.complete_with_tools(messages=[{"role": "user", "content": "hi"}])

    assert call.output is None and call.usage is None
    assert call.error == "RuntimeError: simulated network timeout"
    assert not any(name.startswith("last_") for name in vars(client))  # no per-call state on the shared client
    snap = metrics.snapshot()
    assert snap["counters"]["llm_calls_total{model=gpt-4o-mini,outcome=fallback,protocol=openai}"] == 1
    assert any(r.message == "llm_remote_fallback" for r in caplog.records)


def test_jev_client_logs_http_error_and_records_metric(tmp_path: Path, caplog) -> None:
    metrics.reset()
    cfg = _make_settings(
        tmp_path,
        jev_mode="auto",
        jev_api_key="jev-key",
        jev_base_url="https://example.invalid/systemone",
    )
    transport = httpx.MockTransport(lambda _req: httpx.Response(503, json={"error": "unavailable"}))
    http = httpx.Client(transport=transport)
    jev = JevClient(cfg, http_client=http)

    with caplog.at_level(logging.WARNING, logger="alti.jev"):
        out = jev.decide({"msg": "hi"}, {"q": {"type": "noul", "instructions": "x"}})

    assert out is None
    snap = metrics.snapshot()
    assert snap["counters"]["jev_calls_total{outcome=http_error}"] == 1
    assert any(r.message == "jev_http_error" for r in caplog.records)


def test_trace_records_its_own_turns_llm_input_even_after_another_call(chat_app_factory, monkeypatch) -> None:
    """ARCH-11: the LLM client is shared; a call made by another turn between this turn's call and its
    trace must not swap the prompt or output recorded for this tenant."""
    from src.copilot import agent as agent_module

    client = chat_app_factory(llm_mode="auto", llm_api_key="test-key", llm_base_url="https://api.openai.com/v1")
    agent = client.app.state.collections_agent
    llm = agent._llm

    def echo(*, messages, tools, timeout_seconds):
        return {"content": f"echo: {messages[-1]['content']}", "tool_calls": [], "usage": {"input_tokens": 1}}

    monkeypatch.setattr(llm, "_call_openai", echo)
    engine_append = agent._copilot.append_turn

    def append_then_other_tenant_calls(**kwargs):
        # Another collector's turn uses the same client while this turn is still being recorded.
        llm.complete_with_tools(messages=[{"role": "user", "content": "OTHER TENANT PROMPT"}])
        return engine_append(**kwargs)

    monkeypatch.setattr(agent._copilot, "append_turn", append_then_other_tenant_calls)
    traced: list[dict] = []
    monkeypatch.setattr(agent_module.langfuse_tracer, "record_chat_turn", lambda **kw: traced.append(kw))

    r = client.post("/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": "Tell me about this account"})
    assert r.status_code == 200, r.text
    (trace,) = traced
    assert trace["llm_input"][-1]["content"] == "Tell me about this account"
    assert "OTHER TENANT PROMPT" not in json.dumps(trace["llm_input"]) + json.dumps(trace["llm_output"])
    assert trace["llm_output"]["content"] == "echo: Tell me about this account"


def test_read_tools_are_not_rerun_for_tracing_without_langfuse(chat_app_factory, monkeypatch) -> None:
    """ARCH-15: without Langfuse keys a turn runs each read tool for its answer only, never again for a trace."""
    client = chat_app_factory()
    tools = client.app.state.collections_agent._tools
    calls: list[str] = []
    real = tools.execute_read_tool

    def counting(tctx, name):
        calls.append(name)
        return real(tctx, name)

    monkeypatch.setattr(tools, "execute_read_tool", counting)
    r = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "What have we sent them so far, and did they respond?"},
    )
    assert r.status_code == 200 and r.json()["gold_tools_used"] == ["get_customer_contacts_and_touch_history"]
    assert calls == []  # the deterministic answer formats from the context; the trace adds nothing

    traced: list[dict] = []
    from src.copilot import agent as agent_module

    monkeypatch.setattr(agent_module.langfuse_tracer, "record_chat_turn", lambda **kw: traced.append(kw))
    keyed = chat_app_factory(langfuse_public_key="pk", langfuse_secret_key="sk")
    keyed_tools = keyed.app.state.collections_agent._tools
    monkeypatch.setattr(keyed_tools, "execute_read_tool", counting)
    keyed.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "What have we sent them so far, and did they respond?"},
    )
    assert calls == ["get_customer_contacts_and_touch_history"]
    assert traced[-1]["gold_tool_outputs"]["get_customer_contacts_and_touch_history"]["customer_id"] == "cus_iufrdrca"
