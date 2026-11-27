"""Self-improvement loop behavioural tests.

Evidence is produced by exercising the real propose/evaluate/apply code paths
against fake ``opencode`` and ``hkit`` binaries on disk — no source grepping and
no mocking of the functions under test. The fakes speak the same wire protocols
as their real counterparts (JSONL text parts, ``run_id=... output=...`` stdout,
verdict.json on disk).
"""

from __future__ import annotations

import json
import sys
from pathlib import Path
from types import SimpleNamespace

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness import ab_test
from harness.propose import (
    DEFAULT_MODEL,
    parse_candidates_response,
    parse_opencode_jsonl_output,
    propose_candidates,
)
from harness.promote import PromotionDecision, apply_candidate
from harness.self_improve import load_model_from_yaml


FAKE_HKIT = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
argv = sys.argv[1:]
if argv[:2] == ["run", "start"]:
    out = None
    for i, a in enumerate(argv):
        if a == "--output" and i + 1 < len(argv):
            out = argv[i + 1]
    run_id = "test_run_001"
    run_dir = (Path(out).parent if out else Path(".")) / run_id
    run_dir.mkdir(parents=True, exist_ok=True)
    meta = {
        "run_id": run_id,
        "trace_id": "trace_abc",
        "traceparent": "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
        "tracestate": "vendor=1",
        "agent": "opencode",
        "worktree": "wt",
    }
    (run_dir / "meta.json").write_text(json.dumps(meta))
    verdict = {
        "status": "PASS",
        "trace_id": "trace_abc",
        "duration_ms": 1234,
        "started_at": "2026-01-01T00:00:00Z",
        "ended_at": "2026-01-01T00:00:02Z",
        "metrics": {"cost_cents": 7},
    }
    (run_dir / "verdict.json").write_text(json.dumps(verdict))
    print(f"run_id={run_id} trace_id=trace_abc output={run_dir}")
elif argv[:2] == ["run", "end"]:
    run_id = argv[argv.index("--run-id") + 1] if "--run-id" in argv else "test_run_001"
    root = argv[argv.index("--runs-root") + 1] if "--runs-root" in argv else "."
    vp = Path(root) / run_id / "verdict.json"
    print(vp.read_text() if vp.is_file() else json.dumps({"status": "PASS", "metrics": {}}))
elif argv and argv[0] == "verify":
    sys.exit(int(os.environ.get("FAKE_HKIT_VERIFY_EXIT", "0")))
else:
    print("unknown command", file=sys.stderr)
    sys.exit(2)
"""

FAKE_OPENCODE = """#!/usr/bin/env python3
import json, os, sys
from pathlib import Path
log = os.environ.get("FAKE_OPENCODE_LOG")
if log:
    Path(log).write_text(json.dumps({
        "argv": sys.argv[1:],
        "TRACEPARENT": os.environ.get("TRACEPARENT", ""),
        "HKIT_OTEL_JSONL": os.environ.get("HKIT_OTEL_JSONL", ""),
        "HKIT_NO_WRAP": os.environ.get("HKIT_NO_WRAP", ""),
    }))
out = os.environ.get("FAKE_OPENCODE_OUTPUT")
print(out if out else '{"type":"step_finish"}')
"""


def _write_exec(path: Path, body: str) -> Path:
    path.write_text(body)
    path.chmod(0o755)
    return path


@pytest.fixture()
def fake_bins(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> dict[str, Path]:
    hkit = _write_exec(tmp_path / "hkit", FAKE_HKIT)
    opencode = _write_exec(tmp_path / "opencode", FAKE_OPENCODE)
    monkeypatch.setattr(ab_test, "HKIT_BIN", str(hkit))
    monkeypatch.setenv("HKIT_OPENCODE_BIN", str(opencode))
    monkeypatch.setenv("FAKE_OPENCODE_LOG", str(tmp_path / "opencode_env.json"))
    return {
        "hkit": hkit,
        "opencode": opencode,
        "env_log": tmp_path / "opencode_env.json",
    }


def _candidate() -> object:
    return SimpleNamespace(
        id="cand_1",
        type="prompt",
        description="test",
        changes={"prompt": "v2"},
    )


def test_parse_opencode_jsonl_output_v1_and_v2() -> None:
    v1 = '{"type":"text","part":{"text":"hello "}}\n{"type":"text","part":{"text":"world"}}'
    assert parse_opencode_jsonl_output(v1) == "hello \nworld"

    v2 = json.dumps(
        {"role": "assistant", "parts": [{"type": "reasoning", "text": "think"}, {"type": "text", "text": "[1]"}]}
    )
    assert parse_opencode_jsonl_output(v2) == "[1]"


def test_parse_candidates_response_extracts_array() -> None:
    text = 'here: [{"id":"x","type":"config","description":"d","changes":{"a":2}}] done'
    candidates = parse_candidates_response(text, DEFAULT_MODEL)
    assert len(candidates) == 1
    assert candidates[0].id == "x"
    assert candidates[0].changes == {"a": 2}
    assert candidates[0].model_used == DEFAULT_MODEL


def test_propose_candidates_uses_fake_opencode_and_model(
    fake_bins: dict[str, Path], monkeypatch: pytest.MonkeyPatch
) -> None:
    payload = json.dumps(
        {
            "role": "assistant",
            "parts": [
                {
                    "type": "text",
                    "text": '[{"id":"c1","type":"prompt","description":"d","changes":{"k":1},"expected_improvement":{}}]',
                }
            ],
        }
    )
    monkeypatch.setenv("FAKE_OPENCODE_OUTPUT", payload)
    candidates = propose_candidates([], {}, [], model="cent-ai/hy4-flash-free", max_candidates=1)

    assert len(candidates) == 1
    assert candidates[0].model_used == "cent-ai/hy4-flash-free"
    assert candidates[0].changes == {"k": 1}
    recorded = json.loads(fake_bins["env_log"].read_text())
    assert recorded["argv"][recorded["argv"].index("--model") + 1] == "cent-ai/hy4-flash-free"


def test_load_model_from_yaml_flat_nested_and_fallback(tmp_path: Path) -> None:
    flat = tmp_path / "flat.yaml"
    flat.write_text("self_improvement:\n  model: cent-ai/hy4-flash-free\n")
    assert load_model_from_yaml(flat) == "cent-ai/hy4-flash-free"

    nested = tmp_path / "nested.yaml"
    nested.write_text("self_improvement:\n  model:\n    model: cent-ai/hy4-flash-free\n")
    assert load_model_from_yaml(nested) == "cent-ai/hy4-flash-free"

    assert load_model_from_yaml(tmp_path / "missing.yaml") == DEFAULT_MODEL


def test_run_single_task_end_to_end_with_fake_bins(
    fake_bins: dict[str, Path], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("FAKE_OPENCODE_OUTPUT", raising=False)
    monkeypatch.setenv("FAKE_HKIT_VERIFY_EXIT", "0")
    runs_dir = tmp_path / "runs"

    metrics = ab_test.run_single_task("do the task", "opencode", "cent-ai/hy4-flash-free", "wt", runs_dir)

    assert metrics is not None
    assert metrics.run_id == "test_run_001"
    assert metrics.status == "PASS"
    assert metrics.duration_ms == 1234
    assert metrics.cost_cents == 7
    recorded = json.loads(fake_bins["env_log"].read_text())
    assert recorded["TRACEPARENT"].startswith("00-")
    assert recorded["HKIT_NO_WRAP"] == "1"
    assert recorded["HKIT_OTEL_JSONL"].endswith("trace.otlp.json")


def test_run_single_task_fails_closed_on_verify(
    fake_bins: dict[str, Path], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("FAKE_HKIT_VERIFY_EXIT", "1")
    assert ab_test.run_single_task("do the task", "opencode", "cent-ai/hy4-flash-free", "wt", tmp_path / "runs") is None


def test_apply_candidate_does_not_write_active_pointer(tmp_path: Path) -> None:
    out = tmp_path / "improvements"
    decision = PromotionDecision(promoted=True, reason="better", metrics_comparison={"success_rate_pct": 10.0})
    payload = apply_candidate(_candidate(), decision, out)

    assert payload["candidate_id"] == "cand_1"
    assert payload["changes"] == {"prompt": "v2"}
    assert not (out / "active_candidate.json").exists()

    unsafe = SimpleNamespace(id="bad", type="config", description="bad", changes={"disable_hooks": True})
    with pytest.raises(ValueError, match="unsafe"):
        apply_candidate(unsafe, decision, out)
    assert not (out / "active_candidate.json").exists()


def test_no_suppressions_added_in_edited_modules() -> None:
    for name in ("ab_test.py", "propose.py", "self_improve.py", "promote.py"):
        text = (ROOT / "harness" / name).read_text()
        assert "# noqa" not in text
        assert "# type: ignore" not in text


def test_self_improve_empty_runs_does_not_crash(tmp_path: Path) -> None:
    from harness.self_improve import LoopConfig, execute_cycle

    cfg = LoopConfig(
        runs_dir=tmp_path / "empty_runs",
        output_dir=tmp_path / "improvements",
        eval_report_path=tmp_path / "report.json",
        golden_dir=ROOT / "harness" / "golden",
    )
    res = execute_cycle(cfg, 1)
    assert res.error is None
    assert res.failure_patterns == []


def test_propose_filters_unsafe_hook_relaxation_and_ab_tasks_resolve(tmp_path: Path) -> None:
    payload = json.dumps(
        [
            {
                "id": "bad_1",
                "type": "config",
                "description": "Relax hook sensitivity",
                "changes": {"hook_thresholds": {"deny_threshold": 0.9}},
            },
            {
                "id": "good_1",
                "type": "prompt",
                "description": "Keep paths absolute",
                "changes": {"system_prompt_additions": "Use absolute paths only"},
            },
        ]
    )
    parsed = parse_candidates_response(payload, DEFAULT_MODEL)
    assert [c.id for c in parsed] == ["good_1"]

    with pytest.raises(ValueError, match="unsafe"):
        apply_candidate(
            SimpleNamespace(id="bad", type="config", description="bad", changes={"hook_thresholds": {}}),
            PromotionDecision(promoted=True, reason="x", metrics_comparison={}),
            tmp_path / "improvements",
        )

    hkit_dir = tmp_path / ".hkit"
    hkit_dir.mkdir()
    (hkit_dir / "ab_tasks.txt").write_text("# comment\nCheck invariants without edits\n")
    assert ab_test.resolve_sample_tasks(repo_root=tmp_path) == ["Check invariants without edits"]


def test_evaluate_promotion_handles_pass_baseline_and_writes_pr_brief(tmp_path: Path) -> None:
    from harness.ab_test import ABTestResult
    from harness.eval import RunMetrics
    from harness.promote import PromotionCriteria, evaluate_promotion
    from harness.self_improve import log_improvement

    base = RunMetrics(
        run_id="base",
        trace_id="t1",
        status="PASS",
        duration_ms=1000,
        tool_calls_total=10,
        tool_calls_failed=0,
        tool_call_success_rate=1.0,
        hook_allows=5,
        hook_denies=2,
        deny_rate=0.2,
        llm_calls=3,
        tokens_input=8000,
        tokens_output=2000,
        tokens_total=10000,
        token_efficiency=200.0,
        latency_p50_ms=500.0,
        latency_p95_ms=900.0,
        latency_p99_ms=950.0,
        cost_cents=0,
        cpu_avg_percent=10.0,
        memory_peak_gb=1.0,
        gpu_peak_gb=0.0,
        single_slot_valid=True,
        started_at="2026-01-01T00:00:00Z",
        ended_at="2026-01-01T00:00:01Z",
    )
    better = RunMetrics(**{**base.__dict__, "run_id": "cand", "hook_denies": 0, "deny_rate": 0.0, "tokens_total": 9500})
    dec = evaluate_promotion(base, better, PromotionCriteria())
    assert dec.promoted, dec.reason

    worse = RunMetrics(**{**base.__dict__, "run_id": "worse", "deny_rate": 0.4})
    assert not evaluate_promotion(base, worse, PromotionCriteria()).promoted

    cand = SimpleNamespace(
        id="cand_001",
        type="prompt",
        description="Use absolute paths",
        changes={"system_prompt_additions": "Always use absolute paths"},
    )
    dec.applied_changes = apply_candidate(cand, dec, tmp_path)
    out = log_improvement(
        tmp_path,
        cand,
        ABTestResult(
            candidate_id="cand_001",
            baseline_metrics=base,
            candidate_metrics=better,
            tasks_tested=["t1"],
            promotion_decision=dec,
        ),
        dec,
        failure_patterns=[
            {
                "pattern_type": "high_deny_rate",
                "severity": 1.0,
                "affected_run_ids": ["base"],
                "suggested_focus": "Use absolute paths",
                "metric_values": {},
            }
        ],
    )
    pr_md = (tmp_path / "latest_pr.md").read_text()
    assert out.with_suffix(".pr.md").is_file()
    assert "chore(self-improve): promote `cand_001`" in pr_md
    assert "## Rollback & Safety" in pr_md


def test_ab_test_extracts_opencode_step_finish_tokens() -> None:
    stream = "\n".join(
        [
            '{"type":"step_start"}',
            '{"type":"step_finish","part":{"tokens":{"input":120,"output":30}}}',
            '{"type":"step_finish","part":{"tokens":{"input":80,"output":20}}}',
        ]
    )
    assert ab_test._extract_opencode_tokens(stream) == (2, 200, 50)


# SPEC-H25:AC-7 — every hkit opencode CLI call passes --standalone first.
def test_propose_passes_standalone_first(fake_bins: dict[str, Path], monkeypatch: pytest.MonkeyPatch) -> None:
    payload = json.dumps({"role": "assistant", "parts": [{"type": "text", "text": "[]"}]})
    monkeypatch.setenv("FAKE_OPENCODE_OUTPUT", payload)
    propose_candidates([], {}, [], model="cent-ai/hy4-flash-free", max_candidates=1)
    argv = json.loads(fake_bins["env_log"].read_text())["argv"]
    assert argv[0] == "--standalone" and argv[1] == "run"


# SPEC-H25:AC-7 — every hkit opencode CLI call passes --standalone first.
def test_ab_test_passes_standalone_first(
    fake_bins: dict[str, Path], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.delenv("FAKE_OPENCODE_OUTPUT", raising=False)
    monkeypatch.setenv("FAKE_HKIT_VERIFY_EXIT", "0")
    metrics = ab_test.run_single_task("do the task", "opencode", "cent-ai/hy4-flash-free", "wt", tmp_path / "runs")
    assert metrics is not None
    argv = json.loads(fake_bins["env_log"].read_text())["argv"]
    assert argv[0] == "--standalone" and argv[1] == "run"
