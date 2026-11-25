"""Deterministic OTLP fixtures for the WS7 eval pipeline (harness tooling only).

`write_run()` builds a trace with an exact, hand-checkable set of spans so the
tests can assert the DuckDB metrics against manually counted values. Used by
`harness/tests/test_eval_pipeline.py` and by the `make eval-pipeline` smoke run.
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any


def _attr(key: str, value: str | int, *, as_string: bool = False) -> dict[str, Any]:
    wrapper = "stringValue" if as_string else "intValue"
    return {"key": key, "value": {wrapper: str(value)}}


def _span(
    name: str,
    start_ms: int,
    end_ms: int,
    *,
    status: str = "STATUS_CODE_OK",
    attributes: list[dict[str, Any]] | None = None,
    events: list[dict[str, Any]] | None = None,
) -> dict[str, Any]:
    return {
        "traceId": "0" * 32,
        "spanId": f"{start_ms:016x}",
        "parentSpanId": "",
        "name": name,
        "startTimeUnixNano": str(start_ms * 1_000_000),
        "endTimeUnixNano": str(end_ms * 1_000_000),
        "attributes": attributes or [],
        "events": events or [],
        "status": {"code": status},
    }


def _decision(name: str, value: str) -> dict[str, Any]:
    """Emit the canonical hook event shape: a `hook.pre` span event carrying an
    `hkit.decision` attribute (legacy consumers keyed off the event name)."""
    return {
        "name": "hook.pre",
        "attributes": [_attr(name, value, as_string=True)],
        "timeUnixNano": "1000000000",
    }


def _legacy_decision(value: str) -> dict[str, Any]:
    """Legacy shape: event name is `hkit.decision`, first attribute is the value."""
    return {
        "name": "hkit.decision",
        "attributes": [_attr("hkit.decision", value, as_string=True)],
        "timeUnixNano": "1000000000",
    }


def write_run(
    runs_dir: Path,
    run_id: str,
    *,
    tool_calls: int = 10,
    failed_tools: int = 0,
    llm_calls: int = 3,
    input_tokens: int = 5000,
    output_tokens: int = 1333,
    reasoning_tokens: int = 0,
    cache_read_tokens: int = 0,
    deny_events: int = 0,
    allow_events: int = 0,
    legacy_deny_events: int = 0,
    legacy_allow_events: int = 0,
    status: str = "PASS",
    cost_cents: int = 0,
    single_slot_valid: bool = True,
    latency_ms: int = 2000,
    llm_latencies_ms: list[int] | None = None,
    tool_specs: list[dict[str, Any]] | None = None,
) -> Path:
    """Write trace.otlp.json + verdict.json + resource_profile.json for one run.

    Hook decisions are attached to the first tool span so every decision is
    counted exactly once by harness/queries/anomalies.sql.
    """
    run_dir = runs_dir / run_id
    run_dir.mkdir(parents=True, exist_ok=True)

    spans: list[dict[str, Any]] = []
    latencies = llm_latencies_ms if llm_latencies_ms is not None else [latency_ms] * llm_calls
    cursor_ms = 0
    call_count = max(1, len(latencies))
    # Golden baselines specify tokens per task; distribute exactly across LLM calls.
    in_per_call, in_remainder = divmod(input_tokens, call_count)
    out_per_call, out_remainder = divmod(output_tokens, call_count)
    reas_per_call, reas_remainder = divmod(reasoning_tokens, call_count)
    cache_per_call, cache_remainder = divmod(cache_read_tokens, call_count)
    for index, latency in enumerate(latencies):
        attributes = [
            _attr("gen_ai.usage.input_tokens", in_per_call + (in_remainder if index == 0 else 0)),
            _attr("gen_ai.usage.output_tokens", out_per_call + (out_remainder if index == 0 else 0)),
        ]
        if reasoning_tokens:
            attributes.append(
                _attr("gen_ai.usage.reasoning_tokens", reas_per_call + (reas_remainder if index == 0 else 0))
            )
        if cache_read_tokens:
            attributes.append(
                _attr("gen_ai.usage.cache_read.input_tokens", cache_per_call + (cache_remainder if index == 0 else 0))
            )
        spans.append(
            _span("llm.call", cursor_ms, cursor_ms + latency, attributes=attributes)
        )
        cursor_ms += latency
    total_tools = len(tool_specs) if tool_specs is not None else tool_calls
    for index in range(total_tools):
        events = []
        if index == 0:
            events = [_decision("hkit.decision", "deny") for _ in range(deny_events)]
            events += [_decision("hkit.decision", "allow") for _ in range(allow_events)]
            events += [_legacy_decision("deny") for _ in range(legacy_deny_events)]
            events += [_legacy_decision("allow") for _ in range(legacy_allow_events)]
        spec = tool_specs[index] if tool_specs is not None else {}
        tool_attrs: list[dict[str, Any]] = []
        for k, v in spec.items():
            if k in {"status", "start_ms", "end_ms"} or v is None:
                continue
            tool_attrs.append(_attr(k, str(v), as_string=True))
        status_code = spec.get("status") or ("STATUS_CODE_ERROR" if index < failed_tools else "STATUS_CODE_OK")
        start_ms = int(spec.get("start_ms", index * 100))
        end_ms = int(spec.get("end_ms", start_ms + 50))
        spans.append(
            _span("tool.call", start_ms, end_ms, status=status_code, attributes=tool_attrs, events=events)
        )

    trace = {"resourceSpans": [{"scopeSpans": [{"scope": {"name": "quellbrook.tracing"}, "spans": spans}]}]}
    (run_dir / "trace.otlp.json").write_text(json.dumps(trace, indent=2) + "\n", encoding="utf-8")
    (run_dir / "verdict.json").write_text(
        json.dumps(
            {
                "trace_id": "0" * 32,
                "status": status,
                "duration_ms": latency_ms * max(1, llm_calls),
                "metrics": {"cost_cents": cost_cents},
                "started_at": "2031-03-22T00:00:00Z",
                "ended_at": "2031-03-22T00:00:06Z",
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    (run_dir / "resource_profile.json").write_text(
        json.dumps(
            {
                "cpu_utilization_percent": 25.0,
                "memory_rss_gb": 1.5,
                "gpu_vram_gb": 0.0,
                "single_slot_valid": single_slot_valid,
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    return run_dir
