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

from harness.eval import EvalPipeline, generate_markdown_report  # noqa: E402
from harness.eval_fixtures import write_run  # noqa: E402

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


def test_golden_comparison_detects_regression_over_10pct(tmp_path: Path) -> None:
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

    write_run(
        runs_dir,
        "run_regressed",
        tool_calls=10,
        llm_calls=3,
        input_tokens=15000,
        output_tokens=1000,  # 75% below golden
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
    write_run(runs_dir, "run_refactor", output_tokens=100, llm_latencies_ms=[1000, 2000, 5000])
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
