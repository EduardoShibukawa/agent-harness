#!/usr/bin/env python3
"""Trace-to-metrics eval pipeline (WS7).

Reads OTLP/JSON run traces from `.storage/harness/runs/<run_id>/trace.otlp.json`,
computes per-run metrics with DuckDB, compares them against golden traces, and
emits `eval_report.json` + `eval_report.md` with a CI gate.

This is harness tooling: optional for the product and never imported by
`src/`, `altpay/` or the runtime. The product eval suite stays untouched;
harness gates are `mise run eval-pipeline` and `mise run ci-gate`
(or `uv run python harness/eval.py ...` directly).

Traces follow the OTLP/JSON span shape emitted by `common/tracing.py`;
attributes and events are read via `to_json(span)` + `json_extract_*` with a
JSON cast because DuckDB infers each attribute's `value` struct from the first
file it sees, making typed struct access unstable across heterogeneous runs.

duckdb is a dependency of the root `pyproject.toml` (runtime group), so run this
via `uv run` from the repo root (or `mise run eval-pipeline`).
"""

from __future__ import annotations

import argparse
import json
import statistics
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

duckdb: Any | None
try:
    import duckdb as _duckdb

    duckdb = _duckdb
except ImportError:  # pragma: no cover - installed by `make sync`
    duckdb = None

ROOT = Path(__file__).resolve().parents[1]
RUNS_DIR = ROOT / ".storage" / "harness" / "runs"
GOLDEN_DIR = ROOT / "harness" / "golden"
QUERIES_DIR = ROOT / "harness" / "queries"
REPORT_TEMPLATE = ROOT / "harness" / "report" / "template.md"

DEFAULT_SUCCESS_THRESHOLD = 0.80
DEFAULT_GOLDEN_TOLERANCE_PCT = 10.0
RATIO_ABS_TOL = 0.01

# Span names/attributes/events produced by common.tracing.py and the harness hooks.
TOOL_SPAN = "tool.call"
LLM_SPAN = "llm.call"
INPUT_TOKENS = "gen_ai.usage.input_tokens"
OUTPUT_TOKENS = "gen_ai.usage.output_tokens"
REASONING_TOKENS = "gen_ai.usage.reasoning_tokens"
CACHE_READ_TOKENS = "gen_ai.usage.cache_read.input_tokens"
ERROR_STATUS = "STATUS_CODE_ERROR"

EXPLORE_SEARCH_TOOLS = frozenset({"grep", "glob", "grep_search", "find_by_name"})
EXPLORE_TOOLS = EXPLORE_SEARCH_TOOLS | frozenset({"read", "view_file"})
READ_TOOLS = frozenset({"read", "view_file"})
# Mirror crates/hkit-core/src/hook_payload.rs MUTATING_TOOLS exactly.
MUTATING_TOOLS = frozenset(
    {
        "edit",
        "write",
        "patch",
        "apply_patch",
        "multiedit",
        "write_file",
        "write_to_file",
        "replace_file_content",
        "multi_replace_file_content",
        "notebookedit",
        "notebook_edit",
    }
)

LOWER_IS_BETTER_METRICS = frozenset(
    {
        "tokens_input",
        "tokens_output",
        "tokens_total",
        "tokens_reasoning",
        "tokens_cache_read",
        "cache_miss_calls",
        "cache_miss_tokens",
        "active_tokens",
        "duration_ms",
        "latency_p50_ms",
        "latency_p95_ms",
        "latency_p99_ms",
        "cost_cents",
        "tool_calls_total",
        "tool_calls_failed",
        "hook_denies",
        "deny_rate",
        "llm_calls",
        "full_reads",
        "explore_before_edit",
    }
)
HIGHER_IS_BETTER_METRICS = frozenset({"tool_call_success_rate", "cache_hit_ratio", "hints_delivered"})
EXACT_MATCH_METRICS = frozenset({"status", "single_slot_valid"})
INFORMATIONAL_METRICS = frozenset(
    {
        "run_id",
        "trace_id",
        "started_at",
        "ended_at",
        "hook_allows",
        "read_calls",
        "range_reads",
        "token_efficiency",
        "cpu_avg_percent",
        "memory_peak_gb",
        "gpu_peak_gb",
        "hints_claimed",
        "hints_search",
        "hints_edit",
        "subagent_sessions",
    }
)
RATIO_METRICS = frozenset({"deny_rate", "tool_call_success_rate", "cache_hit_ratio"})

PASS_VERDICTS = frozenset({"PASS", "SUCCESS", "OK", "COMPLETED"})
FAIL_VERDICTS = frozenset({"FAIL", "FAILED", "ERROR", "TIMEOUT"})


def telemetry_complete(metrics: RunMetrics) -> bool:
    """A run is telemetry-complete only when spans and token/read telemetry are intact.

    Prevents silent instrumentation drops (e.g. llm_calls>0 with 0 tokens) from
    masquerading as a -100% improvement under monotonic golden comparisons.
    """
    if metrics.llm_calls == 0 and metrics.tool_calls_total == 0:
        return False
    if metrics.llm_calls > 0 and (metrics.tokens_input + metrics.tokens_output) <= 0:
        return False
    if (metrics.full_reads + metrics.range_reads) > 0 and (
        metrics.full_reads + metrics.range_reads
    ) != metrics.read_calls:
        return False
    return True


def recompute_derived_metrics(metrics: RunMetrics) -> RunMetrics:
    """Recompute derived totals, active tokens, cache-hit ratio, and token efficiency."""
    metrics.tokens_total = metrics.tokens_input + metrics.tokens_output
    metrics.active_tokens = metrics.tokens_input + metrics.tokens_output + metrics.tokens_reasoning
    cache_denom = metrics.tokens_cache_read + metrics.tokens_input
    metrics.cache_hit_ratio = round(metrics.tokens_cache_read / cache_denom, 6) if cache_denom > 0 else 0.0
    metrics.token_efficiency = round(metrics.tokens_output / max(1, metrics.tool_calls_total), 6)
    return metrics


def metric_direction(name: str) -> str:
    """Return comparison direction for a RunMetrics field."""
    if name in LOWER_IS_BETTER_METRICS:
        return "lower_is_better"
    if name in HIGHER_IS_BETTER_METRICS:
        return "higher_is_better"
    if name in EXACT_MATCH_METRICS:
        return "exact"
    return "informational"


@dataclass
class RunMetrics:
    run_id: str
    trace_id: str
    status: str
    duration_ms: int
    tool_calls_total: int
    tool_calls_failed: int
    tool_call_success_rate: float
    hook_allows: int
    hook_denies: int
    deny_rate: float
    llm_calls: int
    tokens_input: int
    tokens_output: int
    tokens_total: int
    token_efficiency: float
    latency_p50_ms: float
    latency_p95_ms: float
    latency_p99_ms: float
    cost_cents: int
    cpu_avg_percent: float | None
    memory_peak_gb: float | None
    gpu_peak_gb: float | None
    single_slot_valid: bool
    started_at: str
    ended_at: str
    tokens_reasoning: int = 0
    tokens_cache_read: int = 0
    active_tokens: int = 0
    cache_hit_ratio: float = 0.0
    read_calls: int = 0
    full_reads: int = 0
    range_reads: int = 0
    explore_before_edit: int = 0
    hints_claimed: int = 0
    hints_delivered: int = 0
    hints_search: int = 0
    hints_edit: int = 0
    subagent_sessions: int = 0
    cache_miss_calls: int = 0
    cache_miss_tokens: int = 0


def _read_json(path: Path) -> dict[str, Any]:
    with path.open(encoding="utf-8") as handle:
        loaded = json.load(handle)
    return loaded if isinstance(loaded, dict) else {}


def _num(value: Any) -> float:
    """Return a finite float from a JSON value, or 0.0 when unusable."""
    try:
        result = float(value)
    except (TypeError, ValueError):
        return 0.0
    return result if result == result and abs(result) != float("inf") else 0.0


def _percentile(values: list[float], quantile: float) -> float:
    """Linear-interpolated percentile (DuckDB quantile_cont equivalent)."""
    if not values:
        return 0.0
    ordered = sorted(values)
    if len(ordered) == 1:
        return ordered[0]
    position = (len(ordered) - 1) * quantile
    lower = int(position)
    upper = min(lower + 1, len(ordered) - 1)
    return ordered[lower] + (ordered[upper] - ordered[lower]) * (position - lower)


def _json_attribute_values(json_text: Any) -> dict[str, Any]:
    """Decode an OTLP JSON attribute array into {key: scalar value}."""
    try:
        attributes = json.loads(json_text or "[]")
    except (TypeError, ValueError):
        return {}
    values: dict[str, Any] = {}
    for attribute in attributes:
        if not isinstance(attribute, dict) or not isinstance(attribute.get("key"), str):
            continue
        value = attribute.get("value")
        if not isinstance(value, dict):
            continue
        for wrapper in ("intValue", "doubleValue", "stringValue", "boolValue"):
            if wrapper in value and value[wrapper] is not None:
                values[attribute["key"]] = value[wrapper]
                break
    return values


class EvalPipeline:
    """DuckDB-backed metrics extractor over OTLP/JSON run traces."""

    def __init__(
        self,
        runs_dir: Path = RUNS_DIR,
        golden_dir: Path = GOLDEN_DIR,
        conn: Any = None,
    ) -> None:
        self.runs_dir = Path(runs_dir)
        self.golden_dir = Path(golden_dir)
        self.conn = conn if conn is not None else (duckdb.connect() if duckdb else None)
        self._setup_views()

    def _has_traces(self) -> bool:
        return any(self.runs_dir.glob("*/trace.otlp.json"))

    def _setup_views(self) -> None:
        """Create a `spans` view with one flat row per OTLP span across all runs."""
        if self.conn is None or not self._has_traces():
            return
        sql = (QUERIES_DIR / "spans.sql").read_text(encoding="utf-8")
        glob = str(self.runs_dir / "*" / "trace.otlp.json").replace("'", "''")
        self.conn.execute(sql.replace("{{TRACE_GLOB}}", glob))

    def _query(self, name: str, run_id: str | None = None) -> list[Any]:
        """Run a SQL query with an optional run_id filter (None = all runs)."""
        if self.conn is None or not self._has_traces():
            return []
        sql = (QUERIES_DIR / name).read_text(encoding="utf-8")
        # The queries use `WHERE run_id = ?`; passing '' matches no real run, so
        # for an unfiltered scan we substitute a tautology (internal SQL only).
        if run_id is None:
            sql = sql.replace("run_id = ?", "run_id IS NOT NULL")
            return self.conn.execute(sql).fetchall()
        return self.conn.execute(sql, [run_id]).fetchall()

    def extract_metrics(
        self,
        run_id: str,
        *,
        span_rows: list[Any] | None = None,
        anomaly_rows: list[Any] | None = None,
    ) -> RunMetrics | None:
        """Extract metrics for one run; returns None when no verdict.json exists."""
        run_dir = self.runs_dir / run_id
        verdict_path = run_dir / "verdict.json"
        if not verdict_path.is_file():
            return None
        verdict = _read_json(verdict_path)

        tool_total = 0
        tool_failed = 0
        llm_calls = 0
        tokens_in = 0
        tokens_out = 0
        tokens_reasoning = 0
        tokens_cache_read = 0
        read_calls = 0
        full_reads = 0
        range_reads = 0
        explore_before_edit = 0
        seen_edit = False
        hints_claimed = 0
        hints_delivered = 0
        hints_search = 0
        hints_edit = 0
        latencies: list[float] = []
        metrics_rows = span_rows if span_rows is not None else [row[1:] for row in self._query("metrics.sql", run_id)]
        for span_name, span_status, start_ns, end_ns, attrs_json in metrics_rows:
            latency = max(0.0, (_num(end_ns) - _num(start_ns)) / 1_000_000)
            if span_name == TOOL_SPAN:
                tool_total += 1
                if span_status == ERROR_STATUS:
                    tool_failed += 1
                attrs = _json_attribute_values(attrs_json)
                tool = str(attrs.get("code.function") or "").strip().lower()
                if tool in READ_TOOLS:
                    read_calls += 1
                    mode = str(attrs.get("hkit.read_mode") or "").strip().lower()
                    if mode == "full":
                        full_reads += 1
                    elif mode == "range":
                        range_reads += 1
                if not seen_edit:
                    if tool in MUTATING_TOOLS:
                        seen_edit = True
                    elif tool in EXPLORE_TOOLS:
                        explore_before_edit += 1
                if str(attrs.get("hkit.hint_claimed") or "").strip().lower() == "true":
                    hints_claimed += 1
                if str(attrs.get("hkit.hint_delivered") or "").strip().lower() == "true":
                    hints_delivered += 1
                    if tool in EXPLORE_SEARCH_TOOLS:
                        hints_search += 1
                    elif tool in MUTATING_TOOLS:
                        hints_edit += 1
            elif span_name == LLM_SPAN:
                llm_calls += 1
                latencies.append(latency)
                attrs = _json_attribute_values(attrs_json)
                tokens_in += int(_num(attrs.get(INPUT_TOKENS)))
                tokens_out += int(_num(attrs.get(OUTPUT_TOKENS)))
                tokens_reasoning += int(_num(attrs.get(REASONING_TOKENS)))
                tokens_cache_read += int(_num(attrs.get(CACHE_READ_TOKENS)))

        hook_allows = 0
        hook_denies = 0
        hook_rows = (
            anomaly_rows if anomaly_rows is not None else [row[1:] for row in self._query("anomalies.sql", run_id)]
        )
        for decision, count in hook_rows:
            amount = int(_num(count))
            if str(decision or "").strip().lower() == "deny":
                hook_denies += amount
            else:
                hook_allows += amount

        tool_success = 1.0 - tool_failed / tool_total if tool_total else 1.0
        hook_total = hook_allows + hook_denies
        deny_rate = hook_denies / hook_total if hook_total else 0.0

        resource: dict[str, Any] = {}
        resource_path = run_dir / "resource_profile.json"
        if resource_path.is_file():
            resource = _read_json(resource_path)

        verdict_status = str(verdict.get("status") or "").strip().upper()
        if verdict_status in PASS_VERDICTS | FAIL_VERDICTS | {"UNKNOWN"}:
            status = verdict_status or "UNKNOWN"
        elif tool_failed or hook_denies:
            status = "SPANS_ERROR"
        else:
            status = "UNKNOWN"

        metrics = verdict.get("metrics") if isinstance(verdict.get("metrics"), dict) else {}
        return recompute_derived_metrics(
            RunMetrics(
                run_id=run_id,
                trace_id=str(verdict.get("trace_id") or ""),
                status=status,
                duration_ms=int(_num(verdict.get("duration_ms"))),
                tool_calls_total=tool_total,
                tool_calls_failed=tool_failed,
                tool_call_success_rate=round(tool_success, 6),
                hook_allows=hook_allows,
                hook_denies=hook_denies,
                deny_rate=round(deny_rate, 6),
                llm_calls=llm_calls,
                tokens_input=tokens_in,
                tokens_output=tokens_out,
                tokens_total=tokens_in + tokens_out,
                token_efficiency=round(tokens_out / max(1, tool_total), 6),
                latency_p50_ms=round(_percentile(latencies, 0.50), 3),
                latency_p95_ms=round(_percentile(latencies, 0.95), 3),
                latency_p99_ms=round(_percentile(latencies, 0.99), 3),
                cost_cents=int(_num(metrics.get("cost_cents"))),
                cpu_avg_percent=resource.get("cpu_utilization_percent"),
                memory_peak_gb=resource.get("memory_rss_gb"),
                gpu_peak_gb=resource.get("gpu_vram_gb"),
                single_slot_valid=bool(resource.get("single_slot_valid", True)),
                started_at=str(verdict.get("started_at") or ""),
                ended_at=str(verdict.get("ended_at") or ""),
                tokens_reasoning=tokens_reasoning,
                tokens_cache_read=tokens_cache_read,
                read_calls=read_calls,
                full_reads=full_reads,
                range_reads=range_reads,
                explore_before_edit=explore_before_edit,
                hints_claimed=hints_claimed,
                hints_delivered=hints_delivered,
                hints_search=hints_search,
                hints_edit=hints_edit,
            )
        )

    def run_all(self) -> list[RunMetrics]:
        """Process every run directory that contains a verdict (two DuckDB scans)."""
        if not self.runs_dir.is_dir():
            return []
        span_rows = self._query("metrics.sql")
        hook_rows = self._query("anomalies.sql")
        spans_by_run: dict[str, list[Any]] = {}
        hooks_by_run: dict[str, list[Any]] = {}
        for row in span_rows:
            spans_by_run.setdefault(str(row[0]), []).append(row[1:])
        for row in hook_rows:
            hooks_by_run.setdefault(str(row[0]), []).append(row[1:])

        results: list[RunMetrics] = []
        for run_dir in sorted(self.runs_dir.iterdir()):
            if run_dir.is_dir() and (run_dir / "verdict.json").is_file():
                metrics = self.extract_metrics(
                    run_dir.name,
                    span_rows=spans_by_run.get(run_dir.name, []),
                    anomaly_rows=hooks_by_run.get(run_dir.name, []),
                )
                if metrics is not None:
                    results.append(metrics)
        return results

    def compare_golden(
        self,
        metrics: RunMetrics,
        golden_name: str,
        tolerance_pct: float = DEFAULT_GOLDEN_TOLERANCE_PCT,
        ratio_abs_tol: float = RATIO_ABS_TOL,
    ) -> dict[str, Any]:
        """Compare run metrics to `harness/golden/<name>/expected_metrics.json` one-sidedly."""
        golden_path = self.golden_dir / golden_name / "expected_metrics.json"
        if not golden_path.is_file():
            return {"status": "NO_GOLDEN", "golden": golden_name, "diffs": {}}

        expected = _read_json(golden_path)
        diffs: dict[str, Any] = {}
        for key, expected_value in expected.items():
            actual_value = getattr(metrics, key, None)
            if actual_value is None:
                continue
            direction = metric_direction(key)
            if direction == "informational":
                diffs[key] = {
                    "expected": expected_value,
                    "actual": actual_value,
                    "direction": "informational",
                    "within_tolerance": True,
                }
            elif direction == "exact":
                matched = actual_value == expected_value
                entry: dict[str, Any] = {
                    "expected": expected_value,
                    "actual": actual_value,
                    "direction": "exact",
                    "within_tolerance": matched,
                }
                if not matched:
                    entry["diff"] = "mismatch"
                diffs[key] = entry
            elif isinstance(expected_value, (int, float)) and not isinstance(expected_value, bool):
                expected_num = float(expected_value)
                actual_num = float(actual_value)
                diff_pct = (
                    ((actual_num - expected_num) / expected_num * 100)
                    if expected_num
                    else (0.0 if actual_num == 0 else 100.0)
                )
                if direction == "lower_is_better":
                    if key in RATIO_METRICS:
                        within = actual_num <= expected_num + ratio_abs_tol
                    elif expected_num > 0:
                        within = actual_num <= expected_num * (1.0 + tolerance_pct / 100.0)
                    else:
                        within = actual_num <= 0.0
                    if expected_num > 0 and diff_pct < -50.0:
                        entry = {"suspicious_improvement": True}
                    else:
                        entry = {}
                else:  # higher_is_better
                    if key in RATIO_METRICS:
                        within = actual_num >= expected_num - ratio_abs_tol
                    elif expected_num > 0:
                        within = actual_num >= expected_num * (1.0 - tolerance_pct / 100.0)
                    else:
                        within = actual_num >= 0.0
                    entry = {}
                entry.update(
                    {
                        "expected": expected_value,
                        "actual": actual_value,
                        "direction": direction,
                        "within_tolerance": within,
                        "diff_pct": round(diff_pct, 4),
                    }
                )
                diffs[key] = entry

        regressions = [
            name
            for name, diff in diffs.items()
            if diff.get("diff") == "mismatch" or not diff.get("within_tolerance", True)
        ]
        return {
            "status": "PASS" if not regressions else "FAIL",
            "golden": golden_name,
            "tolerance_pct": tolerance_pct,
            "ratio_abs_tol": ratio_abs_tol,
            "regressions": regressions,
            "diffs": diffs,
        }

    def generate_report(
        self,
        all_metrics: list[RunMetrics],
        *,
        golden: str | None = None,
        threshold: float = DEFAULT_SUCCESS_THRESHOLD,
    ) -> dict[str, Any]:
        """Build the aggregate report and the CI verdict (PASS/FAIL)."""
        total = len(all_metrics)
        passed = sum(1 for m in all_metrics if m.status in PASS_VERDICTS)
        success_rate = passed / total if total else 0.0
        comparisons = {
            m.run_id: self.compare_golden(m, golden or m.run_id)
            for m in all_metrics
            if golden or (self.golden_dir / m.run_id / "expected_metrics.json").is_file()
        }
        golden_failures = [rid for rid, result in comparisons.items() if result["status"] == "FAIL"]
        violations = [m.run_id for m in all_metrics if not m.single_slot_valid]
        telemetry_incomplete = [m.run_id for m in all_metrics if not telemetry_complete(m)]

        result: dict[str, Any] = {
            "summary": {
                "total_runs": total,
                "passed": passed,
                "failed": total - passed,
                "success_rate": round(success_rate, 6),
                "avg_duration_ms": round(statistics.mean([m.duration_ms for m in all_metrics]), 3) if total else 0.0,
                "avg_tokens_per_task": round(statistics.mean([m.tokens_total for m in all_metrics]), 3)
                if total
                else 0.0,
                "avg_deny_rate": round(statistics.mean([m.deny_rate for m in all_metrics]), 6) if total else 0.0,
                "avg_cost_cents": round(statistics.mean([m.cost_cents for m in all_metrics]), 3) if total else 0.0,
                "single_slot_violations": len(violations),
                "telemetry_incomplete": len(telemetry_incomplete),
            },
            "runs": [asdict(m) for m in all_metrics],
            "golden_comparisons": comparisons,
            "ci_gate": {
                "threshold": threshold,
                "status": (
                    "PASS"
                    if total > 0
                    and success_rate >= threshold
                    and not golden_failures
                    and not violations
                    and not telemetry_incomplete
                    else "FAIL"
                ),
                "reasons": [],
            },
            "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
        }
        reasons: list[str] = result["ci_gate"]["reasons"]
        if total == 0:
            reasons.append("no runs found")
        if success_rate < threshold:
            reasons.append(f"success_rate {success_rate:.1%} < threshold {threshold:.1%}")
        if golden_failures:
            reasons.append(f"golden regressions: {', '.join(golden_failures)}")
        if violations:
            reasons.append(f"single-slot violations: {', '.join(violations)}")
        if telemetry_incomplete:
            reasons.append(
                f"telemetry-incomplete runs (no llm.call/tool.call spans): {', '.join(telemetry_incomplete)}"
            )
        return result


def generate_markdown_report(data: dict[str, Any]) -> str:
    """Render the JSON report through `harness/report/template.md`."""
    template = REPORT_TEMPLATE.read_text(encoding="utf-8")
    summary = data.get("summary")
    if summary is None:
        metrics = data.get("metrics", {})
        comparison = data.get("golden_comparison", {})
        body = "\n".join(
            [
                f"- Status: {metrics.get('status', 'UNKNOWN')}",
                f"- Duration: {metrics.get('duration_ms', 0)} ms",
                f"- Tokens: {metrics.get('tokens_input', 0)} in / {metrics.get('tokens_output', 0)} out",
                f"- Deny rate: {metrics.get('deny_rate', 0):.1%}",
                f"- Cost: {metrics.get('cost_cents', 0)} cents",
                f"- Single-slot: {'valid' if metrics.get('single_slot_valid') else 'violation'}",
                f"- Golden comparison: {comparison.get('status', 'N/A')}",
            ]
        )
        title = f"Eval Report - {metrics.get('run_id', 'unknown')}"
        gate = "N/A"
    else:
        gate = data.get("ci_gate", {}).get("status", "UNKNOWN")
        rows = [
            "| Run | Status | Duration | Tokens | Deny rate | Tool success | Cost | Single-slot |",
            "| --- | --- | --- | --- | --- | --- | --- | --- |",
        ]
        for run in data.get("runs", []):
            rows.append(
                f"| {run['run_id']} | {run['status']} | {run['duration_ms']} ms | {run['tokens_total']} | "
                f"{run['deny_rate']:.1%} | {run['tool_call_success_rate']:.1%} | {run['cost_cents']} cents | "
                f"{'valid' if run['single_slot_valid'] else 'VIOLATION'} |"
            )
        body = "\n".join(
            [
                f"- Total runs: {summary['total_runs']}",
                f"- Passed: {summary['passed']} ({summary['success_rate']:.1%})",
                f"- Failed: {summary['failed']}",
                f"- Avg duration: {summary['avg_duration_ms']:.1f} ms",
                f"- Avg tokens/task: {summary['avg_tokens_per_task']:.0f}",
                f"- Avg deny rate: {summary['avg_deny_rate']:.1%}",
                f"- Avg cost: {summary['avg_cost_cents']} cents",
                f"- Single-slot violations: {summary['single_slot_violations']}",
                f"- Telemetry-incomplete runs: {summary['telemetry_incomplete']}",
                "",
                "## Runs",
                "",
                *rows,
            ]
        )
        title = "Eval Report"
    return (
        template.replace("{{TITLE}}", title)
        .replace("{{TIMESTAMP}}", data.get("timestamp", ""))
        .replace("{{GATE}}", gate)
        .replace("{{BODY}}", body)
    )


def _build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Harness eval pipeline: OTLP traces -> metrics -> verdict -> report")
    parser.add_argument("--run-id", help="Evaluate a single run directory")
    parser.add_argument("--golden", help="Golden trace name to compare against (default: run id)")
    parser.add_argument("--all", action="store_true", help="Evaluate every run and emit the CI gate")
    parser.add_argument(
        "--runs-dir", type=Path, default=RUNS_DIR, help="Root of runs/ (default: .storage/harness/runs)"
    )
    parser.add_argument("--golden-dir", type=Path, default=GOLDEN_DIR, help="Root of golden traces")
    parser.add_argument("--output", type=Path, help="Write JSON report to this path (default: stdout)")
    parser.add_argument("--report-md", type=Path, help="Write Markdown report to this path")
    parser.add_argument(
        "--threshold", type=float, default=DEFAULT_SUCCESS_THRESHOLD, help="CI success-rate threshold (default: 0.80)"
    )
    parser.add_argument(
        "--fail-under",
        type=float,
        default=DEFAULT_SUCCESS_THRESHOLD,
        help="Alias of --threshold (accepted by the documented ci-gate command)",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    args = _build_parser().parse_args(argv)
    threshold = args.threshold if args.threshold != DEFAULT_SUCCESS_THRESHOLD else args.fail_under
    if not args.run_id and not args.all:
        _build_parser().print_help()
        return 1
    if duckdb is None:
        print("harness/eval.py: duckdb is not installed (run `uv sync`)", file=sys.stderr)
        return 2

    pipeline = EvalPipeline(runs_dir=args.runs_dir, golden_dir=args.golden_dir)
    if args.run_id:
        metrics = pipeline.extract_metrics(args.run_id)
        if metrics is None:
            print(f"Run {args.run_id} not found under {args.runs_dir}", file=sys.stderr)
            return 1
        result: dict[str, Any] = {"metrics": asdict(metrics)}
        if args.golden:
            comparison = pipeline.compare_golden(metrics, args.golden)
            result["golden_comparison"] = comparison
            result["ci_gate"] = {"status": comparison["status"], "threshold": threshold}
    else:
        result = pipeline.generate_report(pipeline.run_all(), golden=args.golden, threshold=threshold)

    payload = json.dumps(result, indent=2, sort_keys=True)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(payload + "\n", encoding="utf-8")
        print(f"eval: wrote {args.output}")
    else:
        print(payload)
    if args.report_md:
        args.report_md.parent.mkdir(parents=True, exist_ok=True)
        args.report_md.write_text(generate_markdown_report(result), encoding="utf-8")
        print(f"eval: wrote {args.report_md}")

    if args.all and result.get("ci_gate", {}).get("status") != "PASS":
        reasons = ", ".join(result["ci_gate"].get("reasons", [])) or "unknown"
        print(f"CI GATE FAILED: {reasons}", file=sys.stderr)
        return 1
    if args.run_id and args.golden and result.get("ci_gate", {}).get("status") != "PASS":
        print("CI GATE FAILED: golden regression", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
