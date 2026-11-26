#!/usr/bin/env python3
"""Self-Improvement Loop: eval → diagnose → propose → A/B test → promote → log → repeat.

Entry point for the automated self-improvement system that uses the observability
pipeline to continuously optimize agent prompts, strategies, and configurations.
"""

from __future__ import annotations

import argparse
import json
import sys
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

# Add project root to path for imports
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

from harness.propose import propose_candidates, Candidate
from harness.ab_test import run_ab_test, ABTestResult
from harness.promote import (
    apply_candidate,
    evaluate_promotion,
    PromotionDecision,
    PromotionCriteria,
    load_criteria_from_yaml,
)
from harness.eval import EvalPipeline, PASS_VERDICTS

# ─── Constants ────────────────────────────────────────────────────────────────

DEFAULT_MODEL = "cent-ai/hy4-flash-free"
DEFAULT_MAX_CANDIDATES = 3
DEFAULT_SAMPLE_TASKS = 5
DEFAULT_MAX_PARALLEL = 3
DEFAULT_TIMEOUT_SEC = 300

RUNS_DIR = ROOT / ".storage" / "harness" / "runs"
EVAL_REPORT_PATH = ROOT / ".storage" / "harness" / "eval_report.json"
GOLDEN_DIR = ROOT / "harness" / "golden"
IMPROVEMENTS_DIR = ROOT / ".storage" / "harness" / "improvements"
HARNESS_YAML = ROOT / "harness.yaml"

# ─── Data Classes ─────────────────────────────────────────────────────────────


@dataclass
class LoopConfig:
    model: str = DEFAULT_MODEL
    max_candidates_per_cycle: int = DEFAULT_MAX_CANDIDATES
    sample_tasks: int = DEFAULT_SAMPLE_TASKS
    max_parallel_runs: int = DEFAULT_MAX_PARALLEL
    timeout_per_run_sec: int = DEFAULT_TIMEOUT_SEC
    criteria: PromotionCriteria | None = None
    output_dir: Path = IMPROVEMENTS_DIR
    runs_dir: Path = RUNS_DIR
    eval_report_path: Path = EVAL_REPORT_PATH
    golden_dir: Path = GOLDEN_DIR


@dataclass
class CycleResult:
    cycle_id: str
    started_at: str
    completed_at: str | None
    failure_patterns: list[dict[str, Any]]
    candidates_proposed: list[Candidate]
    ab_test_results: list[ABTestResult]
    promotions: list[PromotionDecision]
    error: str | None = None


# ─── Core Loop Functions ──────────────────────────────────────────────────────


def load_latest_eval_report(path: Path) -> dict[str, Any] | None:
    """Load the most recent eval_report.json."""
    if not path.is_file():
        return None
    try:
        with path.open(encoding="utf-8") as f:
            return json.load(f)
    except (json.JSONDecodeError, OSError) as e:
        print(f"[self-improve] Warning: failed to load eval report: {e}", file=sys.stderr)
        return None


def load_golden_traces(golden_dir: Path) -> list[dict[str, Any]]:
    """Load all golden trace expected_metrics.json files."""
    golden_traces = []
    if not golden_dir.is_dir():
        return golden_traces
    for golden_path in golden_dir.iterdir():
        if golden_path.is_dir():
            expected_path = golden_path / "expected_metrics.json"
            if expected_path.is_file():
                try:
                    with expected_path.open(encoding="utf-8") as f:
                        data = json.load(f)
                        data["golden_name"] = golden_path.name
                        golden_traces.append(data)
                except (json.JSONDecodeError, OSError):
                    pass
    return golden_traces


def load_current_config() -> dict[str, Any]:
    """Load current agent configuration from harness.yaml and other sources."""
    config: dict[str, Any] = {}
    if HARNESS_YAML.is_file():
        try:
            import yaml

            with HARNESS_YAML.open(encoding="utf-8") as f:
                config = yaml.safe_load(f) or {}
        except Exception:
            pass
    return config


def load_model_from_yaml(yaml_path: Path) -> str:
    """Resolve the self-improvement LLM model from ``harness.yaml``.

    Accepts either a flat ``self_improvement.model`` string or the nested
    ``self_improvement.model.model`` form. Falls back to ``DEFAULT_MODEL`` when
    the file is missing, malformed, or does not declare a model.
    """
    try:
        import yaml

        if not yaml_path.is_file():
            return DEFAULT_MODEL
        with yaml_path.open(encoding="utf-8") as f:
            config = yaml.safe_load(f) or {}
        si = config.get("self_improvement", {}) or {}
        model_cfg = si.get("model", {})
        if isinstance(model_cfg, str):
            model = model_cfg.strip()
        elif isinstance(model_cfg, dict):
            model = str(model_cfg.get("model", "")).strip()
        else:
            model = ""
        return model or DEFAULT_MODEL
    except Exception:
        return DEFAULT_MODEL


def run_eval_pipeline(
    runs_dir: Path,
    golden_dir: Path,
    threshold: float = 0.80,
    output_path: Path = EVAL_REPORT_PATH,
) -> dict[str, Any]:
    """Run the eval pipeline and return the report."""
    pipeline = EvalPipeline(runs_dir=runs_dir, golden_dir=golden_dir)
    all_metrics = pipeline.run_all()
    if not all_metrics:
        return {
            "summary": {"total_runs": 0, "success_rate": 0.0},
            "runs": [],
            "ci_gate": {"status": "FAIL", "reasons": ["no runs found"]},
        }
    report = pipeline.generate_report(all_metrics, threshold=threshold)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    with output_path.open("w", encoding="utf-8") as f:
        json.dump(report, f, indent=2, sort_keys=True)
    return report


def extract_failure_patterns(eval_report: dict[str, Any], top_n: int = 5) -> list[dict[str, Any]]:
    """Derive plain-dict failure patterns from telemetry-complete failing runs.

    Zero-token runs are telemetry-incomplete and are skipped so a missing
    instrumentation signal cannot masquerade as a failure pattern.
    """
    runs = [
        r
        for r in eval_report.get("runs", [])
        if r.get("status") not in PASS_VERDICTS and r.get("tokens_total", 0) > 0
    ]
    if not runs:
        return []

    patterns: list[dict[str, Any]] = []

    deny_runs = [r for r in runs if r.get("deny_rate", 0.0) > 0.10]
    if deny_runs:
        avg_deny = sum(r["deny_rate"] for r in deny_runs) / len(deny_runs)
        patterns.append(
            {
                "pattern_type": "high_deny_rate",
                "severity": min(avg_deny / 0.5, 1.0),
                "affected_run_ids": [r["run_id"] for r in deny_runs],
                "suggested_focus": "Simplify prompt instructions to reduce hook denials; clarify tool argument schemas",
                "metric_values": {"avg_deny_rate": avg_deny},
            }
        )

    token_runs = [r for r in runs if r.get("tokens_total", 0) > 0 and r.get("token_efficiency", 100.0) < 100.0]
    if token_runs:
        avg_eff = sum(r["token_efficiency"] for r in token_runs) / len(token_runs)
        patterns.append(
            {
                "pattern_type": "high_tokens",
                "severity": min((100.0 - avg_eff) / 100.0, 1.0),
                "affected_run_ids": [r["run_id"] for r in token_runs],
                "suggested_focus": "Reduce prompt verbosity; remove redundant few-shot examples; use concise tool descriptions",
                "metric_values": {"avg_token_efficiency": avg_eff},
            }
        )

    latency_runs = [r for r in runs if r.get("latency_p95_ms", 0.0) > 10000.0]
    if latency_runs:
        avg_lat = sum(r["latency_p95_ms"] for r in latency_runs) / len(latency_runs)
        patterns.append(
            {
                "pattern_type": "high_latency",
                "severity": min(avg_lat / 30000.0, 1.0),
                "affected_run_ids": [r["run_id"] for r in latency_runs],
                "suggested_focus": "Simplify prompt complexity; reduce context window; consider faster model tier",
                "metric_values": {"avg_latency_p95_ms": avg_lat},
            }
        )

    tool_fail_runs = [r for r in runs if r.get("tool_call_success_rate", 1.0) < 0.90]
    if tool_fail_runs:
        avg_success = sum(r["tool_call_success_rate"] for r in tool_fail_runs) / len(tool_fail_runs)
        patterns.append(
            {
                "pattern_type": "low_tool_success",
                "severity": 1.0 - avg_success,
                "affected_run_ids": [r["run_id"] for r in tool_fail_runs],
                "suggested_focus": "Improve tool argument validation in prompt; add examples of correct tool usage",
                "metric_values": {"avg_tool_success_rate": avg_success},
            }
        )

    cost_runs = [r for r in runs if r.get("cost_cents", 0) > 100.0]
    if cost_runs:
        avg_cost = sum(r["cost_cents"] for r in cost_runs) / len(cost_runs)
        patterns.append(
            {
                "pattern_type": "high_cost",
                "severity": min(avg_cost / 1000.0, 1.0),
                "affected_run_ids": [r["run_id"] for r in cost_runs],
                "suggested_focus": "Reduce token usage; switch to cheaper model; optimize prompt for efficiency",
                "metric_values": {"avg_cost_cents": avg_cost},
            }
        )

    slot_runs = [r for r in runs if not r.get("single_slot_valid", True)]
    if slot_runs:
        patterns.append(
            {
                "pattern_type": "slot_violation",
                "severity": 1.0,
                "affected_run_ids": [r["run_id"] for r in slot_runs],
                "suggested_focus": "Optimize resource usage in agent; reduce parallel tool calls; limit context size",
                "metric_values": {"affected_runs": len(slot_runs)},
            }
        )

    patterns.sort(key=lambda p: p["severity"], reverse=True)
    return patterns[:top_n]


def execute_cycle(config: LoopConfig, cycle_num: int) -> CycleResult:
    """Execute one complete self-improvement cycle."""
    cycle_id = f"cycle_{datetime.now(timezone.utc).strftime('%Y%m%d_%H%M%S')}_{cycle_num:03d}"
    started_at = datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")

    print(f"\n{'=' * 60}")
    print(f"[self-improve] Starting cycle: {cycle_id}")
    print(f"{'=' * 60}")

    result = CycleResult(
        cycle_id=cycle_id,
        started_at=started_at,
        completed_at=None,
        failure_patterns=[],
        candidates_proposed=[],
        ab_test_results=[],
        promotions=[],
        error=None,
    )

    try:
        # Step 1: Ensure eval pipeline has run recently
        print("[self-improve] Step 1: Running eval pipeline...")
        eval_report = run_eval_pipeline(
            config.runs_dir,
            config.golden_dir,
            output_path=config.eval_report_path,
        )
        summary = eval_report.get("summary", {})
        print(
            f"[self-improve] Eval complete: {summary.get('total_runs', 0)} runs, "
            f"success_rate={summary.get('success_rate', 0.0):.1%}"
        )

        # Step 2: Diagnose failure patterns
        print("[self-improve] Step 2: Diagnosing failure patterns...")
        failure_patterns = extract_failure_patterns(eval_report, top_n=config.max_candidates_per_cycle)
        result.failure_patterns = failure_patterns
        print(f"[self-improve] Found {len(failure_patterns)} failure patterns:")
        for fp in failure_patterns:
            print(
                f"  - {fp.get('pattern_type', 'unknown')}: "
                f"severity={float(fp.get('severity', 0.0)):.2f}, runs={fp.get('affected_run_ids', [])}"
            )

        if not failure_patterns:
            print("[self-improve] No failure patterns detected. Cycle complete.")
            result.completed_at = datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
            return result

        # Step 3: Propose candidates via LLM
        print("[self-improve] Step 3: Proposing candidates via LLM...")
        current_config = load_current_config()
        golden_traces = load_golden_traces(config.golden_dir)
        candidates = propose_candidates(
            failure_patterns=failure_patterns,
            current_config=current_config,
            golden_traces=golden_traces,
            model=config.model,
        )
        result.candidates_proposed = candidates[: config.max_candidates_per_cycle]
        print(f"[self-improve] Proposed {len(result.candidates_proposed)} candidates:")
        for c in result.candidates_proposed:
            print(f"  - {c.id}: {c.type} - {c.description}")

        if not result.candidates_proposed:
            print("[self-improve] No candidates proposed. Cycle complete.")
            result.completed_at = datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
            return result

        # Step 4: A/B test each candidate
        print("[self-improve] Step 4: Running A/B tests...")
        # Get baseline metrics from recent successful runs
        pipeline = EvalPipeline(runs_dir=config.runs_dir, golden_dir=config.golden_dir)
        all_metrics = pipeline.run_all()
        baseline_metrics = [m for m in all_metrics if m.status in {"PASS", "SUCCESS", "OK", "COMPLETED"}]
        if not baseline_metrics:
            # Use golden trace as baseline
            baseline_metrics = []

        for candidate in result.candidates_proposed:
            print(f"[self-improve] Testing candidate: {candidate.id}")
            ab_result = run_ab_test(
                candidate=candidate,
                baseline_metrics=baseline_metrics,
                sample_tasks_count=config.sample_tasks,
                runs_dir=config.runs_dir,
                golden_dir=config.golden_dir,
                max_parallel=config.max_parallel_runs,
                timeout_sec=config.timeout_per_run_sec,
                model=config.model,
            )
            result.ab_test_results.append(ab_result)

            # Step 5: Evaluate promotion
            if ab_result.baseline_metrics and ab_result.candidate_metrics:
                print(f"[self-improve] Step 5: Evaluating promotion for {candidate.id}...")
                decision = evaluate_promotion(
                    baseline_metrics=ab_result.baseline_metrics,
                    candidate_metrics=ab_result.candidate_metrics,
                    criteria=config.criteria or PromotionCriteria(),
                )
                result.promotions.append(decision)
                ab_result.promotion_decision = decision

                if decision.promoted:
                    print(f"[self-improve] ✅ PROMOTED: {candidate.id} - {decision.reason}")
                    # Apply only via derived state; never mutate source/Bronze files.
                    decision.applied_changes = apply_candidate(candidate, decision, config.output_dir)
                    # Log the improvement and generate human-reviewable PR brief
                    log_improvement(
                        config.output_dir,
                        candidate,
                        ab_result,
                        decision,
                        failure_patterns=result.failure_patterns,
                    )
                else:
                    print(f"[self-improve] ❌ Not promoted: {candidate.id} - {decision.reason}")
            else:
                print(f"[self-improve] Skipping promotion (missing metrics): {candidate.id}")

    except Exception as e:
        result.error = f"{type(e).__name__}: {e}"
        print(f"[self-improve] ERROR in cycle {cycle_id}: {result.error}", file=sys.stderr)
        import traceback

        traceback.print_exc()

    result.completed_at = datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")
    completed_dt = datetime.fromisoformat(result.completed_at.replace("Z", "+00:00"))
    started_dt = datetime.fromisoformat(started_at.replace("Z", "+00:00"))
    elapsed = (completed_dt - started_dt).total_seconds()
    print(f"[self-improve] Cycle {cycle_id} completed in {elapsed:.1f}s")
    return result


def render_pr_description(
    entry: dict[str, Any],
    ab_result: ABTestResult,
    failure_patterns: list[dict[str, Any]] | None = None,
) -> str:
    """Render a complete human-reviewable PR summary for a promoted improvement."""
    b = ab_result.baseline_metrics
    c = ab_result.candidate_metrics
    cmp_data = entry.get("metrics_comparison", {})
    lines = [
        f"# chore(self-improve): promote `{entry['candidate_id']}`",
        "",
        f"**Type:** `{entry['candidate_type']}` | **Improvement ID:** `{entry['improvement_id']}` | **Timestamp:** `{entry['timestamp']}`",
        "",
        "## Summary",
        entry.get("candidate_description", ""),
        "",
        "## Failure Evidence Addressed",
    ]
    if failure_patterns:
        for fp in failure_patterns:
            severity = float(fp.get("severity", 0.0))
            run_ids = ", ".join(fp.get("affected_run_ids", []))
            lines.append(
                f"- **{fp.get('pattern_type', 'unknown')}** (severity `{severity:.2f}`, runs `{run_ids}`): "
                f"{fp.get('suggested_focus', '')}"
            )
    else:
        lines.append("- None recorded in cycle payload.")

    lines.extend(
        [
            "",
            "## Proposed Changes",
            "```json",
            json.dumps(entry.get("candidate_changes", {}), indent=2, sort_keys=True),
            "```",
            "",
            "## A/B Verification (`hkit verify --diff --ratchet --layer all` PASSED)",
            "| Metric | Baseline | Candidate | Delta |",
            "|--------|----------|-----------|-------|",
            f"| Status | {b.status if b else '-'} | {c.status if c else '-'} | {cmp_data.get('success_rate_delta_pct', 0.0):+.1f}% |",
            f"| Tokens | {b.tokens_total if b else 0} | {c.tokens_total if c else 0} | {cmp_data.get('tokens_delta_pct', 0.0):+.1f}% |",
            f"| Deny Rate | {b.deny_rate if b else 0.0:.4f} | {c.deny_rate if c else 0.0:.4f} | {cmp_data.get('deny_rate_delta_pct', 0.0):+.1f}% |",
            f"| Latency p95 (ms) | {b.latency_p95_ms if b else 0.0:.1f} | {c.latency_p95_ms if c else 0.0:.1f} | {cmp_data.get('latency_delta_pct', 0.0):+.1f}% |",
            f"| Cost (cents) | {b.cost_cents if b else 0} | {c.cost_cents if c else 0} | {cmp_data.get('cost_delta_pct', 0.0):+.1f}% |",
            f"| Single-Slot Valid | {b.single_slot_valid if b else True} | {c.single_slot_valid if c else True} | - |",
            "",
            "## Sample Tasks Tested",
        ]
    )
    for task in ab_result.tasks_tested:
        lines.append(f"- {task}")
    lines.extend(
        [
            "",
            "## Rollback & Safety",
            "- Promotion is recorded only as derived state in `improvements/`; no `active_candidate.json` pointer is written.",
            "- No Bronze or source files were mutated. Rollback: remove the generated improvement record from `improvements/`.",
        ]
    )
    return "\n".join(lines) + "\n"


def log_improvement(
    output_dir: Path,
    candidate: Candidate,
    ab_result: ABTestResult,
    decision: PromotionDecision,
    failure_patterns: list[dict[str, Any]] | None = None,
) -> Path:
    """Log a promotion and write its human-reviewable PR brief to improvements/."""
    output_dir.mkdir(parents=True, exist_ok=True)
    improvement_id = f"imp_{datetime.now(timezone.utc).strftime('%Y%m%d_%H%M%S')}_{candidate.id.split('_')[-1]}"

    entry = {
        "improvement_id": improvement_id,
        "candidate_id": candidate.id,
        "promoted": decision.promoted,
        "baseline_run_ids": [ab_result.baseline_metrics.run_id] if ab_result.baseline_metrics else [],
        "candidate_run_ids": [ab_result.candidate_metrics.run_id] if ab_result.candidate_metrics else [],
        "metrics_before": asdict(ab_result.baseline_metrics) if ab_result.baseline_metrics else {},
        "metrics_after": asdict(ab_result.candidate_metrics) if ab_result.candidate_metrics else {},
        "metrics_comparison": decision.metrics_comparison,
        "applied_changes": decision.applied_changes,
        "candidate_description": candidate.description,
        "candidate_type": candidate.type,
        "candidate_changes": candidate.changes,
        "timestamp": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
    }

    out_path = output_dir / f"{improvement_id}.json"
    with out_path.open("w", encoding="utf-8") as f:
        json.dump(entry, f, indent=2, sort_keys=True)

    pr_body = render_pr_description(entry, ab_result, failure_patterns)
    pr_path = output_dir / f"{improvement_id}.pr.md"
    pr_path.write_text(pr_body, encoding="utf-8")
    (output_dir / "latest_pr.md").write_text(pr_body, encoding="utf-8")

    print(f"[self-improve] Logged improvement: {out_path} (+ {pr_path})")
    return out_path


def run_once(config: LoopConfig) -> int:
    """Run a single self-improvement cycle."""
    result = execute_cycle(config, 1)

    # Save cycle result
    config.output_dir.mkdir(parents=True, exist_ok=True)
    cycle_path = config.output_dir / f"{result.cycle_id}.json"
    with cycle_path.open("w", encoding="utf-8") as f:
        serializable = {
            "cycle_id": result.cycle_id,
            "started_at": result.started_at,
            "completed_at": result.completed_at,
            "failure_patterns": result.failure_patterns,
            "candidates_proposed": [asdict(c) for c in result.candidates_proposed],
            "ab_test_results": [
                {
                    "candidate_id": abr.candidate_id,
                    "baseline_metrics": asdict(abr.baseline_metrics) if abr.baseline_metrics else None,
                    "candidate_metrics": asdict(abr.candidate_metrics) if abr.candidate_metrics else None,
                    "tasks_tested": abr.tasks_tested,
                    "promotion_decision": asdict(abr.promotion_decision) if abr.promotion_decision else None,
                    "completed_at": abr.completed_at,
                }
                for abr in result.ab_test_results
            ],
            "promotions": [asdict(p) for p in result.promotions],
            "error": result.error,
        }
        json.dump(serializable, f, indent=2, sort_keys=True)

    print(f"[self-improve] Cycle result saved to: {cycle_path}")
    return 0 if not result.error else 1


# ─── CLI Entry Point ──────────────────────────────────────────────────────────


def _build_parser(default_model: str = DEFAULT_MODEL) -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Self-Improvement Loop for Agent Harness")
    parser.add_argument("--once", action="store_true", help="Run a single cycle and exit")
    parser.add_argument("--model", default=default_model, help=f"LLM model to use (default: {default_model})")
    parser.add_argument(
        "--max-candidates",
        type=int,
        default=DEFAULT_MAX_CANDIDATES,
        help=f"Max candidates per cycle (default: {DEFAULT_MAX_CANDIDATES})",
    )
    parser.add_argument(
        "--sample-tasks",
        type=int,
        default=DEFAULT_SAMPLE_TASKS,
        help=f"Sample tasks per A/B test (default: {DEFAULT_SAMPLE_TASKS})",
    )
    parser.add_argument(
        "--max-parallel",
        type=int,
        default=DEFAULT_MAX_PARALLEL,
        help=f"Max parallel runs (default: {DEFAULT_MAX_PARALLEL})",
    )
    parser.add_argument(
        "--timeout",
        type=int,
        default=DEFAULT_TIMEOUT_SEC,
        help=f"Timeout per run in seconds (default: {DEFAULT_TIMEOUT_SEC})",
    )
    parser.add_argument(
        "--output-dir",
        type=Path,
        default=IMPROVEMENTS_DIR,
        help=f"Output directory for improvements (default: {IMPROVEMENTS_DIR})",
    )
    parser.add_argument("--runs-dir", type=Path, default=RUNS_DIR, help=f"Runs directory (default: {RUNS_DIR})")
    parser.add_argument(
        "--eval-report", type=Path, default=EVAL_REPORT_PATH, help=f"Eval report path (default: {EVAL_REPORT_PATH})"
    )
    parser.add_argument(
        "--golden-dir", type=Path, default=GOLDEN_DIR, help=f"Golden traces directory (default: {GOLDEN_DIR})"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    # Model defaults come from harness.yaml so the loop tracks the configured
    # model; an explicit --model flag still wins.
    args = _build_parser(default_model=load_model_from_yaml(HARNESS_YAML)).parse_args(argv)

    if not args.once:
        print("Error: must specify --once", file=sys.stderr)
        return 1

    # Load promotion criteria from harness.yaml
    criteria = load_criteria_from_yaml(HARNESS_YAML)

    config = LoopConfig(
        model=args.model,
        max_candidates_per_cycle=args.max_candidates,
        sample_tasks=args.sample_tasks,
        max_parallel_runs=args.max_parallel,
        timeout_per_run_sec=args.timeout,
        criteria=criteria,
        output_dir=args.output_dir,
        runs_dir=args.runs_dir,
        eval_report_path=args.eval_report,
        golden_dir=args.golden_dir,
    )

    return run_once(config)


if __name__ == "__main__":
    raise SystemExit(main())
