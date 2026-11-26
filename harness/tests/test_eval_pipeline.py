"""WS7 eval pipeline contract tests (harness tooling, run by `make test-tooling`).

behavioural evidence: real OTLP/JSON traces -> DuckDB queries -> RunMetrics ->
golden comparison -> JSON/Markdown report -> CI gate exit code. No source grep.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from dataclasses import fields

from harness.eval import (
    EXACT_MATCH_METRICS,
    HIGHER_IS_BETTER_METRICS,
    INFORMATIONAL_METRICS,
    LOWER_IS_BETTER_METRICS,
    MUTATING_TOOLS,
    EvalPipeline,
    RunMetrics,
    generate_markdown_report,
)
from harness.eval_fixtures import write_run

EVAL = ROOT / "harness" / "eval.py"
GOLDEN = ROOT / "harness" / "golden"


def _runs_dir(tmp_path: Path) -> Path:
    runs_dir = tmp_path / "runs"
    runs_dir.mkdir()
    return runs_dir


def _pipeline(runs_dir: Path) -> EvalPipeline:
    return EvalPipeline(runs_dir=runs_dir, golden_dir=GOLDEN)


def test_metrics_match_manual_trace_count(tmp_path: Path) -> None:
    runs_dir = _runs_dir(tmp_path)
    write_run(
        runs_dir,
        "run_001",
        tool_calls=10,
        failed_tools=2,
        llm_calls=3,
        input_tokens=15000,
        output_tokens=4000,
        deny_events=1,
        allow_events=9,
        cost_cents=42,
        llm_latencies_ms=[1000, 2000, 5000],
    )
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_001")
    assert metrics is not None
    assert metrics.tool_calls_total == 10
    assert metrics.tool_calls_failed == 2
    assert metrics.tool_call_success_rate == pytest.approx(0.8)
    assert metrics.hook_denies == 1
    assert metrics.hook_allows == 9
    assert metrics.deny_rate == pytest.approx(0.1)
    assert metrics.llm_calls == 3
    assert metrics.tokens_input == 15000
    assert metrics.tokens_output == 4000
    assert metrics.tokens_total == 19000
    assert metrics.token_efficiency == pytest.approx(400.0)
    assert metrics.latency_p50_ms == pytest.approx(2000.0)
    assert metrics.latency_p95_ms == pytest.approx(4700.0)
    assert metrics.cost_cents == 42
    assert metrics.single_slot_valid is True
    assert metrics.status == "PASS"


def test_hook_decisions_counted_in_canonical_and_legacy_shapes(tmp_path: Path) -> None:
    """`hkit.decision` is an event attribute on hook.pre (canonical), but older
    traces used the event name itself. Both must fold into hook allows/denies."""
    runs_dir = _runs_dir(tmp_path)
    write_run(
        runs_dir,
        "run_canonical",
        tool_calls=4,
        deny_events=2,
        allow_events=3,
    )
    write_run(
        runs_dir,
        "run_legacy",
        tool_calls=4,
        legacy_deny_events=2,
        legacy_allow_events=3,
    )
    pipeline = _pipeline(runs_dir)
    canonical = pipeline.extract_metrics("run_canonical")
    legacy = pipeline.extract_metrics("run_legacy")
    assert canonical is not None and legacy is not None
    assert (canonical.hook_denies, canonical.hook_allows) == (2, 3)
    assert (legacy.hook_denies, legacy.hook_allows) == (2, 3)
    assert canonical.deny_rate == pytest.approx(legacy.deny_rate)


def test_golden_comparison_is_monotonic_and_flags_suspicious_drops(tmp_path: Path) -> None:
    runs_dir = _runs_dir(tmp_path)
    write_run(
        runs_dir,
        "run_golden",
        tool_calls=10,
        llm_calls=3,
        input_tokens=15000,
        output_tokens=4000,
        llm_latencies_ms=[1000, 2000, 5000],
    )
    pipeline = _pipeline(runs_dir)
    baseline = pipeline.extract_metrics("run_golden")
    assert baseline is not None
    assert pipeline.compare_golden(baseline, "simple_refactor")["status"] == "PASS"

    # Improvements (e.g. -60% output tokens) must PASS and flag >50% drop as suspicious_improvement.
    write_run(
        runs_dir,
        "run_improved",
        tool_calls=10,
        llm_calls=3,
        input_tokens=12000,
        output_tokens=1600,
        llm_latencies_ms=[1000, 2000, 5000],
    )
    improved = pipeline.extract_metrics("run_improved")
    assert improved is not None
    improved_cmp = pipeline.compare_golden(improved, "simple_refactor")
    assert improved_cmp["status"] == "PASS"
    assert improved_cmp["diffs"]["tokens_output"]["direction"] == "lower_is_better"
    assert improved_cmp["diffs"]["tokens_output"]["suspicious_improvement"] is True

    # Regressions (+25% output tokens) must FAIL.
    write_run(
        runs_dir,
        "run_regressed",
        tool_calls=10,
        llm_calls=3,
        input_tokens=15000,
        output_tokens=5000,
        llm_latencies_ms=[1000, 2000, 5000],
    )
    regressed = pipeline.extract_metrics("run_regressed")
    assert regressed is not None
    comparison = pipeline.compare_golden(regressed, "simple_refactor")
    assert comparison["status"] == "FAIL"
    assert "tokens_output" in comparison["regressions"]


def test_ci_gate_fails_below_80pct_success(tmp_path: Path) -> None:
    runs_dir = _runs_dir(tmp_path)
    write_run(runs_dir, "run_ok", llm_latencies_ms=[2000, 2000, 2000])
    write_run(runs_dir, "run_bad", status="FAIL", llm_latencies_ms=[2000, 2000, 2000])
    pipeline = _pipeline(runs_dir)
    report = pipeline.generate_report(pipeline.run_all())
    assert report["summary"]["total_runs"] == 2
    assert report["summary"]["success_rate"] == pytest.approx(0.5)
    assert report["ci_gate"]["status"] == "FAIL"
    assert any("success_rate" in reason for reason in report["ci_gate"]["reasons"])

    markdown = generate_markdown_report(report)
    assert "# Eval Report" in markdown
    assert "run_bad" in markdown and "run_ok" in markdown
    assert "**FAIL**" in markdown


def test_cli_all_writes_json_markdown_and_gate(tmp_path: Path) -> None:
    runs_dir = tmp_path / "runs"
    runs_dir.mkdir()
    write_run(runs_dir, "run_001", llm_latencies_ms=[2000, 2000, 2000])
    output = tmp_path / "eval_report.json"
    report_md = tmp_path / "eval_report.md"
    proc = subprocess.run(
        [
            sys.executable,
            str(EVAL),
            "--all",
            "--runs-dir",
            str(runs_dir),
            "--golden-dir",
            str(GOLDEN),
            "--output",
            str(output),
            "--report-md",
            str(report_md),
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 0, proc.stderr
    data = json.loads(output.read_text(encoding="utf-8"))
    assert data["summary"]["total_runs"] == 1
    assert data["ci_gate"]["status"] == "PASS"
    assert "run_001" not in data["golden_comparisons"]  # no golden named run_001
    assert "Total runs: 1" in report_md.read_text(encoding="utf-8")


def test_cli_gate_exit_one_when_success_below_threshold(tmp_path: Path) -> None:
    runs_dir = tmp_path / "runs"
    runs_dir.mkdir()
    write_run(runs_dir, "run_ok", llm_latencies_ms=[2000, 2000, 2000])
    write_run(runs_dir, "run_bad", status="FAIL", single_slot_valid=False, llm_latencies_ms=[2000, 2000, 2000])
    proc = subprocess.run(
        [sys.executable, str(EVAL), "--all", "--runs-dir", str(runs_dir), "--golden-dir", str(GOLDEN)],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 1
    assert "CI GATE FAILED" in proc.stderr


def test_ci_gate_fails_when_run_has_no_llm_or_tool_spans(tmp_path: Path) -> None:
    """A PASS verdict with zero instrumented spans masks a broken agent (e.g. plugin load failure)."""
    runs_dir = _runs_dir(tmp_path)
    # llm_calls=0 emits no llm.call spans; tool_calls=0 emits no tool.call spans,
    # but verdict.json still says PASS. The gate must catch this.
    write_run(runs_dir, "run_uninstrumented", tool_calls=0, llm_calls=0, llm_latencies_ms=[])
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_uninstrumented")
    assert metrics is not None
    assert metrics.llm_calls == 0
    assert metrics.tool_calls_total == 0

    report = pipeline.generate_report([metrics])
    assert report["summary"]["telemetry_incomplete"] == 1
    assert report["ci_gate"]["status"] == "FAIL"
    assert any("telemetry" in reason for reason in report["ci_gate"]["reasons"])


def test_single_run_golden_cli_detects_regression(tmp_path: Path) -> None:
    runs_dir = tmp_path / "runs"
    runs_dir.mkdir()
    write_run(runs_dir, "run_refactor", input_tokens=15000, output_tokens=4000, llm_latencies_ms=[1000, 2000, 5000])
    proc = subprocess.run(
        [
            sys.executable,
            str(EVAL),
            "--run-id",
            "run_refactor",
            "--golden",
            "simple_refactor",
            "--runs-dir",
            str(runs_dir),
            "--golden-dir",
            str(GOLDEN),
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 0, proc.stderr
    result = json.loads(proc.stdout)
    assert result["golden_comparison"]["status"] == "PASS"

    shutil.rmtree(runs_dir / "run_refactor")
    write_run(runs_dir, "run_refactor", output_tokens=5000, llm_latencies_ms=[1000, 2000, 5000])
    proc = subprocess.run(
        [
            sys.executable,
            str(EVAL),
            "--run-id",
            "run_refactor",
            "--golden",
            "simple_refactor",
            "--runs-dir",
            str(runs_dir),
            "--golden-dir",
            str(GOLDEN),
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        timeout=30,
    )
    assert proc.returncode == 1
    assert json.loads(proc.stdout)["golden_comparison"]["status"] == "FAIL"


def test_duckdb_scales_to_100_runs_under_one_second(tmp_path: Path) -> None:
    import time

    runs_dir = _runs_dir(tmp_path)
    for index in range(100):
        write_run(runs_dir, f"run_{index:03d}", tool_calls=10, llm_calls=3, input_tokens=15000, output_tokens=4000)
    started = time.perf_counter()
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.run_all()
    report = pipeline.generate_report(metrics)
    elapsed = time.perf_counter() - started
    assert len(metrics) == 100
    assert report["summary"]["success_rate"] == 1.0
    assert elapsed < 1.0, f"100-run DuckDB scan took {elapsed:.3f}s (target < 1s)"


def _spec(tool: str, **attrs: str) -> dict[str, str]:
    """Build one tool_specs entry with a `code.function` tool name and extra attrs."""
    return {"code.function": tool, **attrs}


def test_telemetry_complete_fails_when_tokens_missing_on_llm_calls(tmp_path: Path) -> None:
    """llm_calls > 0 with zero input/output tokens is a silent instrumentation drop -> FAIL."""
    runs_dir = _runs_dir(tmp_path)
    write_run(runs_dir, "run_no_tokens", tool_calls=4, llm_calls=2, input_tokens=0, output_tokens=0)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_no_tokens")
    assert metrics is not None
    assert metrics.llm_calls > 0
    assert metrics.tokens_input == 0 and metrics.tokens_output == 0

    report = pipeline.generate_report([metrics])
    assert report["ci_gate"]["status"] == "FAIL"
    assert any("telemetry" in reason for reason in report["ci_gate"]["reasons"])


def test_telemetry_complete_fails_when_read_mode_incomplete(tmp_path: Path) -> None:
    """Some read spans carry hkit.read_mode but not all -> full+range != read_calls -> FAIL."""
    runs_dir = _runs_dir(tmp_path)
    specs = [
        _spec("read", **{"hkit.read_mode": "full"}),
        _spec("view_file", **{"hkit.read_mode": "range"}),
        _spec("read"),
    ]
    write_run(runs_dir, "run_partial_read_mode", tool_specs=specs)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_partial_read_mode")
    assert metrics is not None
    assert metrics.read_calls == 3
    assert metrics.full_reads + metrics.range_reads == 2
    assert metrics.full_reads + metrics.range_reads != metrics.read_calls

    report = pipeline.generate_report([metrics])
    assert report["ci_gate"]["status"] == "FAIL"
    assert any("telemetry" in reason for reason in report["ci_gate"]["reasons"])


def test_extracts_reasoning_cache_and_read_metrics(tmp_path: Path) -> None:
    """Reasoning/cache tokens, active_tokens, cache_hit_ratio, read_calls and read modes."""
    runs_dir = _runs_dir(tmp_path)
    specs = [
        _spec("read", **{"hkit.read_mode": "full"}),
        _spec("view_file", **{"hkit.read_mode": "range"}),
        _spec("read", **{"hkit.read_mode": "full"}),
    ]
    write_run(
        runs_dir,
        "run_tokens",
        llm_calls=2,
        input_tokens=1000,
        output_tokens=500,
        reasoning_tokens=200,
        cache_read_tokens=4000,
        tool_specs=specs,
    )
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_tokens")
    assert metrics is not None
    assert metrics.tokens_reasoning == 200
    assert metrics.tokens_cache_read == 4000
    assert metrics.tokens_total == 1500
    assert metrics.active_tokens == 1700
    assert metrics.cache_hit_ratio == pytest.approx(4000 / 5000)
    assert metrics.read_calls == 3
    assert metrics.full_reads == 2
    assert metrics.range_reads == 1


def test_explore_before_edit_stops_at_first_mutating_tool(tmp_path: Path) -> None:
    """Exploration spans before the first mutation are counted; spans after it are not."""
    runs_dir = _runs_dir(tmp_path)
    specs = [
        _spec("read"),
        _spec("grep"),
        _spec("view_file"),
        _spec("edit"),
        _spec("glob"),
        _spec("read"),
    ]
    write_run(runs_dir, "run_edit", tool_specs=specs)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_edit")
    assert metrics is not None
    assert metrics.explore_before_edit == 3


def test_explore_before_edit_without_any_edit(tmp_path: Path) -> None:
    """With no mutating span, every exploration span counts."""
    runs_dir = _runs_dir(tmp_path)
    specs = [_spec("read"), _spec("grep"), _spec("glob"), _spec("find_by_name")]
    write_run(runs_dir, "run_no_edit", tool_specs=specs)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_no_edit")
    assert metrics is not None
    assert metrics.explore_before_edit == 4


def test_explore_before_edit_ties_broken_by_span_ordinal(tmp_path: Path) -> None:
    """Equal start_ms spans are ordered by span_ordinal from metrics.sql, not file order."""
    runs_dir = _runs_dir(tmp_path)
    # All spans share start_ms=0; declaration order is edit then explores, so the
    # edit must be seen first and explore_before_edit must be 0.
    specs = [
        _spec("edit", start_ms=0, end_ms=1),
        _spec("read", start_ms=0, end_ms=1),
        _spec("grep", start_ms=0, end_ms=1),
    ]
    write_run(runs_dir, "run_tie", tool_specs=specs)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_tie")
    assert metrics is not None
    assert metrics.explore_before_edit == 0


def test_extracts_hint_metrics(tmp_path: Path) -> None:
    """hints_claimed/hints_delivered/hints_search/hints_edit derive from tool spans."""
    runs_dir = _runs_dir(tmp_path)
    specs = [
        _spec("grep", **{"hkit.hint_claimed": "true", "hkit.hint_delivered": "true"}),
        _spec("glob", **{"hkit.hint_delivered": "true"}),
        _spec("edit", **{"hkit.hint_claimed": "true", "hkit.hint_delivered": "true"}),
        _spec("read", **{"hkit.hint_claimed": "true", "hkit.hint_delivered": "false"}),
    ]
    write_run(runs_dir, "run_hints", tool_specs=specs)
    pipeline = _pipeline(runs_dir)
    metrics = pipeline.extract_metrics("run_hints")
    assert metrics is not None
    assert metrics.hints_claimed == 3
    assert metrics.hints_delivered == 3
    assert metrics.hints_search == 2
    assert metrics.hints_edit == 1


def test_compare_golden_ratio_abs_tol_and_informational(tmp_path: Path) -> None:
    """Ratios use absolute tolerance; informational fields never fail a comparison."""
    golden_dir = tmp_path / "golden" / "ratios"
    golden_dir.mkdir(parents=True)
    (golden_dir / "expected_metrics.json").write_text(
        json.dumps({"deny_rate": 0.10, "cache_hit_ratio": 0.90, "tokens_output": 1000, "hints_claimed": 6}),
        encoding="utf-8",
    )
    runs_dir = _runs_dir(tmp_path)
    pipeline = EvalPipeline(runs_dir=runs_dir, golden_dir=tmp_path / "golden")
    metrics = RunMetrics(
        run_id="r",
        trace_id="t",
        status="PASS",
        duration_ms=1,
        tool_calls_total=1,
        tool_calls_failed=0,
        tool_call_success_rate=1.0,
        hook_allows=9,
        hook_denies=1,
        deny_rate=0.105,
        llm_calls=1,
        tokens_input=100,
        tokens_output=1000,
        tokens_total=1100,
        token_efficiency=1000.0,
        latency_p50_ms=0.0,
        latency_p95_ms=0.0,
        latency_p99_ms=0.0,
        cost_cents=0,
        cpu_avg_percent=None,
        memory_peak_gb=None,
        gpu_peak_gb=None,
        single_slot_valid=True,
        started_at="",
        ended_at="",
        cache_hit_ratio=0.895,
        hints_claimed=0,
    )
    result = pipeline.compare_golden(metrics, "ratios")
    assert result["status"] == "PASS"
    assert result["diffs"]["deny_rate"]["within_tolerance"] is True
    assert result["diffs"]["deny_rate"]["direction"] == "lower_is_better"
    assert result["diffs"]["cache_hit_ratio"]["within_tolerance"] is True
    assert result["diffs"]["cache_hit_ratio"]["direction"] == "higher_is_better"
    assert result["diffs"]["hints_claimed"]["direction"] == "informational"
    assert result["diffs"]["hints_claimed"]["within_tolerance"] is True

    # Informational drift and a >1% ratio regression must FAIL.
    metrics.deny_rate = 0.12
    metrics.hints_claimed = 999
    result = pipeline.compare_golden(metrics, "ratios")
    assert result["status"] == "FAIL"
    assert "deny_rate" in result["regressions"]
    assert "hints_claimed" not in result["regressions"]


def test_runmetrics_fields_partition_exactly_into_four_directions() -> None:
    """All 37 RunMetrics fields belong to exactly one direction set (disjoint, sum == 37)."""
    expected_fields = {field.name for field in fields(RunMetrics)}
    assert len(expected_fields) == 37

    groups = [
        LOWER_IS_BETTER_METRICS,
        HIGHER_IS_BETTER_METRICS,
        EXACT_MATCH_METRICS,
        INFORMATIONAL_METRICS,
    ]
    assert sum(len(group) for group in groups) == 37
    union: set[str] = set()
    for group in groups:
        assert not union.intersection(group), "direction sets must be disjoint"
        union |= set(group)
    assert union == expected_fields


def test_mutating_tools_parity_with_rust_hook_state() -> None:
    """harness.eval.MUTATING_TOOLS mirrors hkit-core hook_payload.rs MUTATING_TOOLS exactly."""
    hook_payload = (ROOT / "crates" / "hkit-core" / "src" / "hook_payload.rs").read_text(encoding="utf-8")
    marker = "pub const MUTATING_TOOLS: &[&str] = &["
    start = hook_payload.index(marker) + len(marker)
    end = hook_payload.index("];", start)
    body = "\n".join(
        line for line in hook_payload[start:end].splitlines() if not line.strip().startswith("//")
    )
    rust_tools = frozenset(part.strip().strip('"') for part in body.split(",") if '"' in part)
    assert rust_tools
    assert MUTATING_TOOLS == rust_tools
