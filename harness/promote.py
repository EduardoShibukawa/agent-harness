#!/usr/bin/env python3
"""Promotion criteria and evaluation for self-improvement loop.

Defines the configurable criteria for promoting a candidate improvement
and evaluates whether a candidate meets those criteria.
"""

from __future__ import annotations

import json
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


@dataclass
class PromotionCriteria:
    """Configurable thresholds for promoting a candidate improvement."""

    min_success_rate_improvement_pct: float = 5.0  # +5% success rate required
    max_tokens_regression_pct: float = -10.0  # -10% tokens (reduction is good)
    max_deny_rate_regression_pct: float = -20.0  # -20% deny rate (reduction is good)
    min_latency_improvement_pct: float = 0.0  # 0% latency improvement (no regression)
    min_cost_improvement_pct: float = 0.0  # 0% cost improvement (no increase)

    def __post_init__(self) -> None:
        # Ensure values make sense: negative means "must reduce", positive means "must increase"
        pass


@dataclass
class PromotionDecision:
    """Result of evaluating a candidate against promotion criteria."""

    promoted: bool
    reason: str
    metrics_comparison: dict[str, Any]
    applied_changes: dict[str, Any] | None = None


def load_criteria_from_yaml(yaml_path: Path) -> PromotionCriteria:
    """Load promotion criteria from harness.yaml, with defaults as fallback."""
    try:
        import yaml

        if not yaml_path.is_file():
            return PromotionCriteria()
        with yaml_path.open(encoding="utf-8") as f:
            config = yaml.safe_load(f) or {}
        si = config.get("self_improvement", {})
        promo = si.get("promotion_criteria", {})
        return PromotionCriteria(
            min_success_rate_improvement_pct=promo.get("min_success_rate_improvement_pct", 5.0),
            max_tokens_regression_pct=promo.get("max_tokens_regression_pct", -10.0),
            max_deny_rate_regression_pct=promo.get("max_deny_rate_regression_pct", -20.0),
            min_latency_improvement_pct=promo.get("min_latency_improvement_pct", 0.0),
            min_cost_improvement_pct=promo.get("min_cost_improvement_pct", 0.0),
        )
    except Exception:
        return PromotionCriteria()


def evaluate_promotion(
    baseline_metrics: Any,
    candidate_metrics: Any,
    criteria: PromotionCriteria,
) -> PromotionDecision:
    """Evaluate whether a candidate should be promoted based on metrics comparison.

    Args:
        baseline_metrics: RunMetrics from baseline runs
        candidate_metrics: RunMetrics from candidate runs
        criteria: PromotionCriteria thresholds

    Returns:
        PromotionDecision with promoted flag and detailed reasoning
    """
    # Convert to dict if dataclass
    if hasattr(baseline_metrics, "__dataclass_fields__"):
        baseline = asdict(baseline_metrics)
    else:
        baseline = baseline_metrics

    if hasattr(candidate_metrics, "__dataclass_fields__"):
        candidate = asdict(candidate_metrics)
    else:
        candidate = candidate_metrics

    # Calculate deltas
    comparison: dict[str, Any] = {}

    # Success rate delta (positive = improvement)
    baseline_success = 1.0 if baseline.get("status") in ("PASS", "SUCCESS", "OK", "COMPLETED") else 0.0
    candidate_success = 1.0 if candidate.get("status") in ("PASS", "SUCCESS", "OK", "COMPLETED") else 0.0
    success_rate_delta = candidate_success - baseline_success
    comparison["success_rate_delta_pct"] = round(success_rate_delta * 100, 2)

    # Tokens delta (negative = improvement, i.e., fewer tokens)
    baseline_tokens = baseline.get("tokens_total", 0)
    candidate_tokens = candidate.get("tokens_total", 0)
    tokens_delta_pct = 0.0
    if baseline_tokens > 0:
        tokens_delta_pct = ((candidate_tokens - baseline_tokens) / baseline_tokens) * 100
    comparison["tokens_delta_pct"] = round(tokens_delta_pct, 2)

    # Deny rate delta (negative = improvement, i.e., fewer denials)
    baseline_deny = baseline.get("deny_rate", 0.0)
    candidate_deny = candidate.get("deny_rate", 0.0)
    deny_rate_delta = candidate_deny - baseline_deny
    deny_rate_delta_pct = 0.0
    if baseline_deny > 0:
        deny_rate_delta_pct = (deny_rate_delta / baseline_deny) * 100
    comparison["deny_rate_delta_pct"] = round(deny_rate_delta_pct, 2)

    # Latency delta (negative = improvement)
    baseline_latency = baseline.get("latency_p95_ms", 0.0)
    candidate_latency = candidate.get("latency_p95_ms", 0.0)
    latency_delta_pct = 0.0
    if baseline_latency > 0:
        latency_delta_pct = ((candidate_latency - baseline_latency) / baseline_latency) * 100
    comparison["latency_delta_pct"] = round(latency_delta_pct, 2)

    # Cost delta (negative = improvement)
    baseline_cost = baseline.get("cost_cents", 0)
    candidate_cost = candidate.get("cost_cents", 0)
    cost_delta_pct = 0.0
    if baseline_cost > 0:
        cost_delta_pct = ((candidate_cost - baseline_cost) / baseline_cost) * 100
    comparison["cost_delta_pct"] = round(cost_delta_pct, 2)

    # Single slot validity
    comparison["single_slot_baseline"] = baseline.get("single_slot_valid", True)
    comparison["single_slot_candidate"] = candidate.get("single_slot_valid", True)

    # Check criteria without demanding impossible deltas over already-optimal baselines.
    checks = []
    reasons = []

    # 1. Success rate: improve by >= min_success_rate_improvement_pct when < 100%, never regress when already 100%
    if baseline_success >= 1.0:
        if candidate_success >= 1.0:
            checks.append(True)
        else:
            checks.append(False)
            reasons.append("success_rate regressed below 100% baseline")
    elif success_rate_delta * 100 >= criteria.min_success_rate_improvement_pct:
        checks.append(True)
    else:
        checks.append(False)
        reasons.append(
            f"success_rate delta {success_rate_delta * 100:.1f}% < required {criteria.min_success_rate_improvement_pct:.1f}%"
        )

    # 2. Tokens & Deny rate: never regress; when target <= 0, require >=1 measurable improvement on a non-zero baseline metric
    tokens_regression_cap = max(0.0, criteria.max_tokens_regression_pct)
    deny_regression_cap = max(0.0, criteria.max_deny_rate_regression_pct)
    if baseline_tokens > 0 and tokens_delta_pct > tokens_regression_cap:
        checks.append(False)
        reasons.append(f"tokens delta {tokens_delta_pct:.1f}% > allowed {tokens_regression_cap:.1f}%")
    elif candidate_deny > baseline_deny and deny_rate_delta_pct > deny_regression_cap:
        checks.append(False)
        reasons.append(f"deny_rate delta {deny_rate_delta_pct:.1f}% > allowed {deny_regression_cap:.1f}%")
    else:
        checks.append(True)

    improved_tokens = baseline_tokens > 0 and tokens_delta_pct <= criteria.max_tokens_regression_pct
    improved_deny = baseline_deny > 0 and deny_rate_delta_pct <= criteria.max_deny_rate_regression_pct
    improved_success = baseline_success < 1.0 and success_rate_delta * 100 >= criteria.min_success_rate_improvement_pct
    needs_gain = (criteria.max_tokens_regression_pct < 0 and baseline_tokens > 0) or (
        criteria.max_deny_rate_regression_pct < 0 and baseline_deny > 0
    )
    if needs_gain and not (improved_tokens or improved_deny or improved_success):
        checks.append(False)
        reasons.append(
            f"no target improvement met (tokens={tokens_delta_pct:.1f}% vs {criteria.max_tokens_regression_pct:.1f}%, "
            f"deny_rate={deny_rate_delta_pct:.1f}% vs {criteria.max_deny_rate_regression_pct:.1f}%)"
        )
    else:
        checks.append(True)

    # 4. Latency: must not increase more than min_latency_improvement_pct
    if baseline_latency > 0 and latency_delta_pct > criteria.min_latency_improvement_pct:
        checks.append(False)
        reasons.append(f"latency delta {latency_delta_pct:.1f}% > allowed {criteria.min_latency_improvement_pct:.1f}%")
    else:
        checks.append(True)

    # 5. Cost: must not increase more than min_cost_improvement_pct
    if cost_delta_pct <= criteria.min_cost_improvement_pct:
        checks.append(True)
    else:
        checks.append(False)
        reasons.append(f"cost delta {cost_delta_pct:.1f}% > allowed {criteria.min_cost_improvement_pct:.1f}%")

    # 6. Single slot: candidate must not violate if baseline didn't
    if baseline.get("single_slot_valid", True) and not candidate.get("single_slot_valid", True):
        checks.append(False)
        reasons.append("single_slot_valid: baseline PASS but candidate FAIL")
    else:
        checks.append(True)

    promoted = all(checks)
    reason = "All criteria met" if promoted else "; ".join(reasons)

    comparison["criteria"] = {
        "min_success_rate_improvement_pct": criteria.min_success_rate_improvement_pct,
        "max_tokens_regression_pct": criteria.max_tokens_regression_pct,
        "max_deny_rate_regression_pct": criteria.max_deny_rate_regression_pct,
        "min_latency_improvement_pct": criteria.min_latency_improvement_pct,
        "min_cost_improvement_pct": criteria.min_cost_improvement_pct,
    }

    return PromotionDecision(
        promoted=promoted,
        reason=reason,
        metrics_comparison=comparison,
        applied_changes=None,  # Set by caller if promoted
    )


def apply_candidate(candidate: Any, decision: PromotionDecision, output_dir: Path) -> dict[str, Any]:
    """Persist a promoted candidate as the active improvement for the next run.

    This writes *only* to derived state under ``output_dir`` (by convention
    ``.storage/harness/improvements/``). It never mutates Bronze/source files:
    no prompts, configs or code are edited in place. The active candidate is a
    stable pointer that downstream runs may opt into consuming.

    Returns the exact payload written to disk.
    """
    changes = getattr(candidate, "changes", None)
    if not isinstance(changes, dict):
        changes = {}
    blocked = {"hook_thresholds", "protected_paths", "disable_hooks", "bypass_hooks"}
    if any(k in blocked for k in changes):
        raise ValueError("Refusing to apply candidate with unsafe invariant overrides")
    payload: dict[str, Any] = {
        "schema": 1,
        "candidate_id": getattr(candidate, "id", None),
        "candidate_type": getattr(candidate, "type", None),
        "description": getattr(candidate, "description", ""),
        "changes": changes,
        "reason": decision.reason,
        "metrics_comparison": decision.metrics_comparison,
        "applied_at": datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
    }
    output_dir.mkdir(parents=True, exist_ok=True)
    active_path = output_dir / "active_candidate.json"
    with active_path.open("w", encoding="utf-8") as f:
        json.dump(payload, f, indent=2, sort_keys=True)
    return payload


def load_criteria_from_json(json_path: Path) -> PromotionCriteria:
    """Load promotion criteria from a JSON file."""
    with json_path.open(encoding="utf-8") as f:
        data = json.load(f)
    return PromotionCriteria(**data)


def save_criteria_to_json(criteria: PromotionCriteria, json_path: Path) -> None:
    """Save promotion criteria to a JSON file."""
    json_path.parent.mkdir(parents=True, exist_ok=True)
    with json_path.open("w", encoding="utf-8") as f:
        json.dump(asdict(criteria), f, indent=2)


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description="Evaluate promotion criteria")
    parser.add_argument("--baseline", type=Path, required=True, help="Baseline RunMetrics JSON")
    parser.add_argument("--candidate", type=Path, required=True, help="Candidate RunMetrics JSON")
    parser.add_argument("--criteria", type=Path, help="PromotionCriteria JSON (optional)")
    parser.add_argument("--harness-yaml", type=Path, help="Load criteria from harness.yaml")
    parser.add_argument("--output", type=Path, help="Write decision to this path")
    args = parser.parse_args()

    import json
    from harness.eval import RunMetrics

    # Load metrics
    with args.baseline.open(encoding="utf-8") as f:
        baseline_data = json.load(f)
    with args.candidate.open(encoding="utf-8") as f:
        candidate_data = json.load(f)

    baseline = RunMetrics(**baseline_data) if isinstance(baseline_data, dict) else baseline_data
    candidate = RunMetrics(**candidate_data) if isinstance(candidate_data, dict) else candidate_data

    # Load criteria
    if args.criteria:
        criteria = load_criteria_from_json(args.criteria)
    elif args.harness_yaml:
        criteria = load_criteria_from_yaml(args.harness_yaml)
    else:
        criteria = PromotionCriteria()

    # Evaluate
    decision = evaluate_promotion(baseline, candidate, criteria)

    # Output
    result = asdict(decision)
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        with args.output.open("w", encoding="utf-8") as f:
            json.dump(result, f, indent=2)
        print(f"Decision written to {args.output}")
    else:
        print(json.dumps(result, indent=2))

    return 0 if decision.promoted else 1


if __name__ == "__main__":
    raise SystemExit(main())
