#!/usr/bin/env python3
"""Failure pattern diagnosis for self-improvement loop.

Analyzes eval reports to identify top-N failure patterns that candidates
should address.
"""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any


@dataclass
class FailurePattern:
    pattern_type: str  # "high_deny_rate" | "high_tokens" | "high_latency" | "low_tool_success" | "high_cost" | "slot_violation"
    severity: float    # 0.0 - 1.0
    affected_run_ids: list[str]
    suggested_focus: str  # prompt area to improve
    metric_values: dict[str, float]  # actual values


# Thresholds for flagging patterns (configurable via harness.yaml later)
THRESHOLDS = {
    "deny_rate": 0.10,           # >10% deny rate
    "token_efficiency": 100.0,   # <100 tokens/output per tool call
    "latency_p95_ms": 10000.0,   # >10s p95 latency
    "tool_call_success_rate": 0.90,  # <90% tool success
    "cost_cents": 100.0,         # >$1 per run
    "single_slot_valid": False,  # violation
}


def diagnose_failure_patterns(
    eval_report: dict[str, Any],
    top_n: int = 5,
    thresholds: dict[str, Any] | None = None,
) -> list[FailurePattern]:
    """Identify top-N failure patterns in an eval report.

    Args:
        eval_report: Output from EvalPipeline.generate_report()
        top_n: Maximum number of patterns to return
        thresholds: Optional custom thresholds (merges with defaults)

    Returns:
        List of FailurePattern sorted by severity (descending)
    """
    if thresholds is None:
        thresholds = {}
    effective_thresholds = {**THRESHOLDS, **thresholds}

    patterns: list[FailurePattern] = []
    runs = eval_report.get("runs", [])

    if not runs:
        return patterns

    # 1. High deny rate
    deny_runs = [
        r for r in runs
        if r.get("deny_rate", 0) > effective_thresholds.get("deny_rate", 0.10)
    ]
    if deny_runs:
        avg_deny = sum(r["deny_rate"] for r in deny_runs) / len(deny_runs)
        severity = min(avg_deny / 0.5, 1.0)  # cap at 50% deny rate
        patterns.append(FailurePattern(
            pattern_type="high_deny_rate",
            severity=severity,
            affected_run_ids=[r["run_id"] for r in deny_runs],
            suggested_focus="Simplify prompt instructions to reduce hook denials; clarify tool argument schemas",
            metric_values={
                "avg_deny_rate": avg_deny,
                "max_deny_rate": max(r["deny_rate"] for r in deny_runs),
                "affected_runs": len(deny_runs),
            }
        ))

    # 2. High tokens / low token efficiency (skip telemetry-incomplete zero-token runs)
    token_runs = [
        r for r in runs
        if r.get("tokens_total", 0) > 0
        and r.get("token_efficiency", float("inf")) < effective_thresholds.get("token_efficiency", 100.0)
    ]
    if token_runs:
        avg_eff = sum(r["token_efficiency"] for r in token_runs) / len(token_runs)
        severity = min((100.0 - avg_eff) / 100.0, 1.0)
        patterns.append(FailurePattern(
            pattern_type="high_tokens",
            severity=severity,
            affected_run_ids=[r["run_id"] for r in token_runs],
            suggested_focus="Reduce prompt verbosity; remove redundant few-shot examples; use concise tool descriptions",
            metric_values={
                "avg_token_efficiency": avg_eff,
                "avg_tokens_total": sum(r["tokens_total"] for r in token_runs) / len(token_runs),
                "affected_runs": len(token_runs),
            }
        ))

    # 3. High latency
    latency_runs = [
        r for r in runs
        if r.get("latency_p95_ms", 0) > effective_thresholds.get("latency_p95_ms", 10000.0)
    ]
    if latency_runs:
        avg_lat = sum(r["latency_p95_ms"] for r in latency_runs) / len(latency_runs)
        severity = min(avg_lat / 30000.0, 1.0)  # cap at 30s
        patterns.append(FailurePattern(
            pattern_type="high_latency",
            severity=severity,
            affected_run_ids=[r["run_id"] for r in latency_runs],
            suggested_focus="Simplify prompt complexity; reduce context window; consider faster model tier",
            metric_values={
                "avg_latency_p95_ms": avg_lat,
                "max_latency_p95_ms": max(r["latency_p95_ms"] for r in latency_runs),
                "affected_runs": len(latency_runs),
            }
        ))

    # 4. Low tool call success rate
    tool_fail_runs = [
        r for r in runs
        if r.get("tool_call_success_rate", 1.0) < effective_thresholds.get("tool_call_success_rate", 0.90)
    ]
    if tool_fail_runs:
        avg_success = sum(r["tool_call_success_rate"] for r in tool_fail_runs) / len(tool_fail_runs)
        severity = 1.0 - avg_success
        patterns.append(FailurePattern(
            pattern_type="low_tool_success",
            severity=severity,
            affected_run_ids=[r["run_id"] for r in tool_fail_runs],
            suggested_focus="Improve tool argument validation in prompt; add examples of correct tool usage",
            metric_values={
                "avg_tool_success_rate": avg_success,
                "avg_failed_tools": sum(r["tool_calls_failed"] for r in tool_fail_runs) / len(tool_fail_runs),
                "affected_runs": len(tool_fail_runs),
            }
        ))

    # 5. High cost
    cost_runs = [
        r for r in runs
        if r.get("cost_cents", 0) > effective_thresholds.get("cost_cents", 100.0)
    ]
    if cost_runs:
        avg_cost = sum(r["cost_cents"] for r in cost_runs) / len(cost_runs)
        severity = min(avg_cost / 1000.0, 1.0)  # cap at $10
        patterns.append(FailurePattern(
            pattern_type="high_cost",
            severity=severity,
            affected_run_ids=[r["run_id"] for r in cost_runs],
            suggested_focus="Reduce token usage; switch to cheaper model; optimize prompt for efficiency",
            metric_values={
                "avg_cost_cents": avg_cost,
                "max_cost_cents": max(r["cost_cents"] for r in cost_runs),
                "affected_runs": len(cost_runs),
            }
        ))

    # 6. Single-slot violations
    slot_runs = [
        r for r in runs
        if not r.get("single_slot_valid", True)
    ]
    if slot_runs:
        patterns.append(FailurePattern(
            pattern_type="slot_violation",
            severity=1.0,
            affected_run_ids=[r["run_id"] for r in slot_runs],
            suggested_focus="Optimize resource usage in agent; reduce parallel tool calls; limit context size",
            metric_values={
                "affected_runs": len(slot_runs),
            }
        ))

    # Sort by severity descending and return top N
    patterns.sort(key=lambda p: p.severity, reverse=True)
    return patterns[:top_n]


def load_eval_report(path: Path) -> dict[str, Any]:
    """Load eval report from JSON file."""
    with path.open(encoding="utf-8") as f:
        return json.load(f)


def save_patterns(patterns: list[FailurePattern], path: Path) -> None:
    """Save failure patterns to JSON file."""
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as f:
        json.dump([asdict(p) for p in patterns], f, indent=2)


def main() -> int:
    import argparse
    parser = argparse.ArgumentParser(description="Diagnose failure patterns from eval report")
    parser.add_argument("--eval-report", type=Path, required=True, help="Path to eval_report.json")
    parser.add_argument("--output", type=Path, help="Write patterns to this path")
    parser.add_argument("--top-n", type=int, default=5, help="Maximum patterns to return")
    args = parser.parse_args()

    eval_report = load_eval_report(args.eval_report)
    patterns = diagnose_failure_patterns(eval_report, top_n=args.top_n)

    if args.output:
        save_patterns(patterns, args.output)
        print(f"Wrote {len(patterns)} patterns to {args.output}")
    else:
        for p in patterns:
            print(f"{p.pattern_type}: severity={p.severity:.2f}, runs={len(p.affected_run_ids)}, focus={p.suggested_focus}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())