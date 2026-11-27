"""Camada 2B — contract tests do verificador de eficiência ratchet.

Evidência comportamental: validação Draft 2020-12 do baseline, ingestão de
`opencode session export` com paridade OTLP <= 1%, mediana sobre todos os runs,
e o veredito trifásico (PASS / FAIL / INCONCLUSIVE). Nenhum source-grep; os
dados vêm da fixture gravada e de `RunMetrics` construídos explicitamente.
"""

from __future__ import annotations

import json
import sys
from dataclasses import fields
from pathlib import Path
from typing import Any

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness import efficiency_eval
from harness.eval import RunMetrics, recompute_derived_metrics
from harness.efficiency_eval import (
    EfficiencyConfigError,
    BASELINE_PATH,
    FIXTURE_PATH,
    evaluate_efficiency_gate,
    load_efficiency_baseline,
    main,
    median_metrics,
    metrics_from_opencode_export,
    print_rebase_patch,
)


def _assistant(input_tokens: int, cache_read: int = 0, parts: list[dict[str, Any]] | None = None) -> dict[str, Any]:
    message: dict[str, Any] = {
        "info": {"role": "assistant"},
        "tokens": {"input": input_tokens, "output": 0, "cache": {"read": cache_read}},
    }
    if parts is not None:
        message["parts"] = parts
    return message


def _export(messages: list[dict[str, Any]], session_id: str = "ses_test") -> dict[str, Any]:
    return {"info": {"id": session_id}, "messages": messages}


def _good_metrics(**overrides: Any) -> RunMetrics:
    """Run limpo que satisfaz todos os invariantes e o ratchet atual."""
    values: dict[str, Any] = {
        "run_id": "run_clean",
        "trace_id": "trace_clean",
        "status": "PASS",
        "duration_ms": 405600,
        "tool_calls_total": 65,
        "tool_calls_failed": 0,
        "tool_call_success_rate": 1.0,
        "hook_allows": 0,
        "hook_denies": 0,
        "deny_rate": 0.0,
        "llm_calls": 44,
        "tokens_input": 106016,
        "tokens_output": 10796,
        "tokens_total": 116812,
        "token_efficiency": 0.0,
        "latency_p50_ms": 1000.0,
        "latency_p95_ms": 2000.0,
        "latency_p99_ms": 3000.0,
        "cost_cents": 0,
        "cpu_avg_percent": None,
        "memory_peak_gb": None,
        "gpu_peak_gb": None,
        "single_slot_valid": True,
        "started_at": "2026-01-01T00:00:00Z",
        "ended_at": "2026-01-01T00:06:45Z",
        "tokens_reasoning": 12602,
        "tokens_cache_read": 3137792,
        "active_tokens": 0,
        "cache_hit_ratio": 0.0,
        "read_calls": 22,
        "full_reads": 10,
        "range_reads": 12,
        "explore_before_edit": 23,
        "hints_claimed": 6,
        "hints_delivered": 6,
        "hints_search": 1,
        "hints_edit": 5,
    }
    values.update(overrides)
    return recompute_derived_metrics(RunMetrics(**values))


def _fixture() -> dict[str, Any]:
    return json.loads(FIXTURE_PATH.read_text(encoding="utf-8"))


# ---------------------------------------------------------------------------
# A. Baseline — validação Draft 2020-12 e coerção de policy
# ---------------------------------------------------------------------------


def test_load_baseline_validates_draft2020_and_policy() -> None:
    baseline = load_efficiency_baseline()
    assert baseline["version"] == 1
    policy = baseline["policy"]
    assert policy["min_runs"] == 3
    assert policy["aggregation"] == "median"
    assert policy["tolerance_pct"] == pytest.approx(10.0)
    assert policy["ratio_abs_tol"] == pytest.approx(0.01)
    assert policy["cache_eviction_floor"] == pytest.approx(0.95)
    assert policy["small_count_slack"] == 2
    assert policy["gate_mode"] == "advisory_until_n3_arms"
    assert set(baseline["arms"]) == {"no_harness", "pre_pr2", "current_ratchet"}
    # Campos ausentes em pre_pr2 usam null, nunca 0 / deserialização em RunMetrics.
    assert baseline["arms"]["pre_pr2"]["explore_before_edit"] is None


def test_load_baseline_rejects_schema_violation(tmp_path: Path) -> None:
    import jsonschema

    invalid = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))
    invalid["version"] = 2
    path = tmp_path / "bad_schema.json"
    path.write_text(json.dumps(invalid), encoding="utf-8")
    # O baseline inválido também falha no validador Draft 2020-12 direto.
    schema = json.loads((ROOT / "schemas" / "efficiency_baseline.schema.json").read_text(encoding="utf-8"))
    with pytest.raises(jsonschema.ValidationError):
        jsonschema.Draft202012Validator(schema).validate(invalid)
    with pytest.raises(EfficiencyConfigError, match="schema violation"):
        load_efficiency_baseline(path)


def test_load_baseline_rejects_bad_policy_coercion(tmp_path: Path) -> None:
    invalid = json.loads(BASELINE_PATH.read_text(encoding="utf-8"))
    invalid["policy"]["aggregation"] = "mean"
    path = tmp_path / "bad_policy.json"
    path.write_text(json.dumps(invalid), encoding="utf-8")
    with pytest.raises(EfficiencyConfigError, match="aggregation"):
        load_efficiency_baseline(path)


def test_print_rebase_patch_never_mutates_baseline(capsys: pytest.CaptureFixture[str]) -> None:
    before = BASELINE_PATH.read_bytes()
    print_rebase_patch(_good_metrics(), load_efficiency_baseline())
    assert "current_ratchet" in capsys.readouterr().out
    assert BASELINE_PATH.read_bytes() == before


# ---------------------------------------------------------------------------
# B. Agregação — mediana sobre TODOS os runs
# ---------------------------------------------------------------------------


def test_median_metrics_recomputes_derived_and_uses_middle_value() -> None:
    runs = [
        _good_metrics(tokens_input=100000),
        _good_metrics(tokens_input=106016),
        _good_metrics(tokens_input=120000),
    ]
    median = median_metrics(runs)
    # (100000 + 106016 + 120000) / 3 não é a mediana; mediana = 106016.
    assert median.tokens_input == 106016
    assert median.active_tokens == 106016 + 10796 + 12602
    assert median.cache_hit_ratio == pytest.approx(_good_metrics().cache_hit_ratio, abs=1e-6)
    assert median.status == "PASS"
    assert median.single_slot_valid is True
    assert median.run_id.startswith("median_")


def test_median_metrics_status_mixed_and_booleans_via_all() -> None:
    runs = [
        _good_metrics(),
        _good_metrics(status="FAIL", single_slot_valid=False),
        _good_metrics(),
    ]
    median = median_metrics(runs)
    assert median.status == "MIXED"
    assert median.single_slot_valid is False


# ---------------------------------------------------------------------------
# C. Ingestão — opencode session export + cross-check OTLP (paridade <= 1%)
# ---------------------------------------------------------------------------


def test_metrics_from_export_counts_tokens_and_tools() -> None:
    run = metrics_from_opencode_export(_fixture())
    assert run.llm_calls == 2
    assert run.tokens_input == 239124
    assert run.tokens_output == 22628
    assert run.tokens_reasoning == 28439
    assert run.tool_calls_total == 5
    assert run.full_reads == 2
    assert run.range_reads == 1
    assert run.read_calls == 3
    assert run.explore_before_edit == 3
    assert run.hint_delivery_gaps == 0


def test_metrics_from_opencode_v2_export_shape() -> None:
    v2_export = {
        "info": {"id": "ses_v2_min", "time": {"created": 1700000000000, "updated": 1700000010000}},
        "messages": [
            {"type": "user", "id": "u1"},
            {
                "type": "assistant",
                "id": "a1",
                "time": {"created": 1700000001000, "completed": 1700000003000},
                "tokens": {"input": 1000, "output": 100, "reasoning": 50, "cache": {"read": 9000}},
                "content": [
                    {"type": "tool", "name": "read", "state": {"status": "completed", "input": {"offset": 0}}},
                    {"type": "tool", "name": "read", "state": {"status": "completed", "input": {"limit": 20}}},
                    {"type": "tool", "name": "grep", "state": {"status": "completed", "input": {"pattern": "x"}}},
                    {"type": "tool", "name": "edit", "state": {"status": "completed", "input": {"filePath": "a.py"}}},
                ],
            },
        ],
    }
    run = metrics_from_opencode_export(v2_export)
    assert run.llm_calls == 1
    assert run.tokens_input == 1000
    assert run.tokens_output == 100
    assert run.tokens_reasoning == 50
    assert run.tokens_cache_read == 9000
    assert run.tool_calls_total == 4
    assert run.full_reads == 1
    assert run.range_reads == 1
    assert run.explore_before_edit == 3


def test_export_vs_otlp_parity_within_1pct() -> None:
    run = metrics_from_opencode_export(_fixture())
    # Trace OTLP com duration 0.5% maior: deltas relativos devem ficar <= 1%.
    trace_values = {f.name: getattr(run, f.name) for f in fields(RunMetrics)}
    trace_values["duration_ms"] = int(run.duration_ms * 1.005)
    trace = RunMetrics(**trace_values)
    aligned = metrics_from_opencode_export(_fixture(), trace)
    parity: dict[str, float] = aligned.hint_parity
    assert parity
    assert all(abs(delta) <= 0.01 for delta in parity.values())
    assert parity["duration_ms"] == pytest.approx(0.005, abs=1e-3)


def test_hint_delivery_gaps_uses_claimed_minus_delivered() -> None:
    trace = _good_metrics(hints_claimed=6, hints_delivered=4)
    run = metrics_from_opencode_export(_fixture(), trace)
    assert run.hints_claimed == 6
    assert run.hints_delivered == 4
    assert run.hint_delivery_gaps == 2


# ---------------------------------------------------------------------------
# D. Veredito trifásico
# ---------------------------------------------------------------------------


def test_gate_pass() -> None:
    baseline = load_efficiency_baseline()
    report = evaluate_efficiency_gate(_good_metrics(), baseline, total_runs=3)
    assert report["verdict"] == "PASS"
    assert report["regressions"] == []
    assert report["rebase_eligible"] is True
    assert report["invariants"]["hints_delivered_floor"] is True
    assert report["invariants"]["hint_delivery_gaps_zero"] is True


def test_gate_fail_on_ratchet_regression() -> None:
    baseline = load_efficiency_baseline()
    # tokens_input inflado empurra active_tokens acima do teto do ratchet,
    # mantendo cache_hit_ratio ~0.951 (acima do piso 0.95).
    report = evaluate_efficiency_gate(_good_metrics(tokens_input=160000), baseline, total_runs=3)
    assert report["verdict"] == "FAIL"
    assert "current_ratchet.active_tokens" in report["regressions"]
    assert report["rebase_eligible"] is False


def test_gate_inconclusive_when_two_of_three_flagged() -> None:
    baseline = load_efficiency_baseline()
    report = evaluate_efficiency_gate(_good_metrics(), baseline, flagged=2, total_runs=3)
    assert report["verdict"] == "INCONCLUSIVE"
    assert report["rebase_eligible"] is False
    assert any("cache_eviction" in w for w in report["warnings"])


def test_gate_inconclusive_when_median_below_cache_floor() -> None:
    baseline = load_efficiency_baseline()
    # tokens_cache_read=0 -> cache_hit_ratio=0 < 0.95, mesmo com flagged=0.
    report = evaluate_efficiency_gate(_good_metrics(tokens_cache_read=0), baseline, total_runs=3)
    assert report["verdict"] == "INCONCLUSIVE"
    assert any("cache_eviction" in w for w in report["warnings"])


def test_gate_hard_floor_replaces_hints_delivered_one_sided() -> None:
    baseline = load_efficiency_baseline()
    # hints_delivered=1 (< 6 do ratchet) deve PASSAR por causa do piso duro >= 1.
    report = evaluate_efficiency_gate(_good_metrics(hints_delivered=1), baseline, total_runs=3)
    assert report["verdict"] == "PASS"
    assert report["current_ratchet"]["hints_delivered"]["floor"] == 1


def test_gate_advisory_no_harness_does_not_block() -> None:
    baseline = load_efficiency_baseline()
    # active_tokens acima do no_harness em modo advisory -> warning, não Falha.
    report = evaluate_efficiency_gate(
        _good_metrics(tokens_input=200000),
        baseline,
        gate_mode="advisory_until_n3_arms",
        total_runs=3,
    )
    assert any(w.startswith("no_harness.active_tokens") for w in report["warnings"])
    assert report["no_harness"]["enforced"] is False


def test_gate_enforced_no_harness_blocks() -> None:
    baseline = load_efficiency_baseline()
    report = evaluate_efficiency_gate(
        _good_metrics(tokens_input=160000),
        baseline,
        gate_mode="enforced",
        enforce_no_harness=True,
        total_runs=3,
    )
    assert "no_harness.active_tokens" in report["regressions"]
    assert report["verdict"] == "FAIL"


# ---------------------------------------------------------------------------
# E. CLI offline — exit codes e pipeline completo
# ---------------------------------------------------------------------------


def test_cli_offline_fixture_detects_regression(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    runs_dir = tmp_path / "runs"
    run_dir = runs_dir / "run_fixture"
    run_dir.mkdir(parents=True)
    (run_dir / "session_export.json").write_text(FIXTURE_PATH.read_text(encoding="utf-8"), encoding="utf-8")
    code = main(["--evaluate-runs-dir", str(runs_dir)])
    out = capsys.readouterr().out
    # active_tokens da fixture (~290k) > teto do ratchet (~142k) -> FAIL / exit 1.
    assert code == 1
    assert "VERDICT: FAIL" in out


def test_cli_config_error_exits_two(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    code = main(["--baseline", str(tmp_path / "missing.json"), "--export", str(FIXTURE_PATH)])
    assert code == 2
    assert "config error" in capsys.readouterr().err


def test_cli_no_input_exits_two(capsys: pytest.CaptureFixture[str]) -> None:
    assert main([]) == 2
    assert "use --evaluate-runs-dir" in capsys.readouterr().err


def test_gate_accepts_per_run_telemetry_ok_when_median_sum_differs() -> None:
    baseline = load_efficiency_baseline()
    # Independent medians across runs can leave full_reads + range_reads != read_calls.
    med = _good_metrics(read_calls=24, full_reads=10, range_reads=12)
    report = evaluate_efficiency_gate(med, baseline, total_runs=3, telemetry_ok=True)
    assert report["verdict"] == "PASS"
    assert report["invariants"]["telemetry_complete"] is True


# ---------------------------------------------------------------------------
# F. SPEC-H25 — collector removido, subagentes e cache misses
# ---------------------------------------------------------------------------


def test_live_collector_deleted() -> None:
    # SPEC-H25:AC-1
    with pytest.raises(SystemExit) as excinfo:
        main(["--live"])
    assert excinfo.value.code == 2
    source = Path(efficiency_eval.__file__).read_text(encoding="utf-8")
    assert "_live_runs" not in source
    assert "session export" not in source


def test_runs_from_dir_uses_sanitized_export_and_subagent_children(tmp_path: Path) -> None:
    # SPEC-H25:AC-1
    run_dir = tmp_path / "run_1"
    run_dir.mkdir()
    (run_dir / "session_export.sanitized.json").write_text(json.dumps(_fixture()), encoding="utf-8")
    children = run_dir / "subagents"
    children.mkdir()
    child = _export([_assistant(100), _assistant(200)], "ses_child")
    (children / "child.json").write_text(json.dumps(child), encoding="utf-8")
    runs, _, read = efficiency_eval._runs_from_dir(tmp_path, 0.95)
    assert read == 1
    assert len(runs) == 1
    assert runs[0].subagent_sessions == 1


def test_subagent_session_ids_in_message_order() -> None:
    # SPEC-H25:AC-2
    parts = [
        {"type": "tool", "tool": "read", "state": {"status": "completed"}},
        {"type": "tool", "tool": "subagent", "state": {"metadata": {"sessionID": "ses_child"}}},
        {"type": "tool", "tool": "task", "state": {"metadata": {"sessionID": "ses_task"}}},
        {"type": "tool", "tool": "task", "state": {"metadata": {"sessionID": ""}}},
    ]
    export = _export([_assistant(100, parts=parts)])
    assert efficiency_eval.subagent_session_ids(export) == ["ses_child", "ses_task"]


def test_subagent_session_ids_v2_content_and_synthetic_links() -> None:
    # SPEC-H26:AC-8
    tool_part = {"type": "tool", "name": "subagent", "state": {"metadata": {"sessionID": "ses_a"}}}
    messages: list[dict[str, Any]] = [
        {"type": "assistant", "content": [tool_part]},
        {"type": "assistant", "content": [tool_part]},
        {"type": "synthetic", "metadata": {"source": "subagent", "childID": "ses_a"}},
        {"type": "synthetic", "metadata": {"source": "subagent", "childID": "ses_b"}},
        {"type": "synthetic", "metadata": {"source": "hkit", "childID": "ses_c"}},
    ]
    assert efficiency_eval.subagent_session_ids(_export(messages)) == ["ses_a", "ses_b"]


def test_child_exports_are_aggregated_into_parent() -> None:
    # SPEC-H25:AC-2
    parent = _fixture()
    parent["messages"][0]["parts"].append(
        {"type": "tool", "tool": "subagent", "state": {"metadata": {"sessionID": "ses_child"}}}
    )
    child = _export([_assistant(100), _assistant(200)], "ses_child")
    assert efficiency_eval.subagent_session_ids(parent) == ["ses_child"]
    baseline = metrics_from_opencode_export(parent)
    combined = metrics_from_opencode_export(parent, children=[child])
    assert baseline.llm_calls == 2
    assert baseline.tokens_input == 239124
    assert baseline.subagent_sessions == 0
    assert combined.llm_calls == baseline.llm_calls + 2
    assert combined.tokens_input == baseline.tokens_input + 300
    assert combined.subagent_sessions == 1


def test_full_cache_miss_counts_input_of_evicted_call() -> None:
    # SPEC-H25:AC-3
    messages = [
        _assistant(12000, 1000),
        _assistant(1000, 110000),
        _assistant(110000, 2800),
        _assistant(700, 113000),
    ]
    run = metrics_from_opencode_export(_export(messages))
    assert run.cache_miss_calls == 1
    assert run.cache_miss_tokens == 110000


def test_growing_prefix_is_not_a_cache_miss() -> None:
    # SPEC-H25:AC-3
    run = metrics_from_opencode_export(_export([_assistant(12000, 1000), _assistant(22000, 20000)]))
    assert run.cache_miss_calls == 0
    assert run.cache_miss_tokens == 0
