"""SPEC-H59 T04 — metrics per model x profile x task type and the promotion gate.

Normalizes existing A/B runner rows and receipt/event fields into one
:class:`Observation`, aggregates them for AC-4 and applies the AC-5 promotion rule.
It adds no telemetry, never writes, and an unknown profile falls back to the
conservative ``local``.
"""

from __future__ import annotations

from collections.abc import Iterable
from dataclasses import dataclass
from typing import Any

PROFILES = ("frontier", "middle", "local")
FALLBACK_PROFILE = "local"
# A promotion decides a default for a model/task class; below this sample it stays a hunch.
MIN_COMPARISON_RUNS = 5
_VERDICTS = ("PASS", "FAIL")


def normalize_profile(name: Any) -> str:
    """The named profile, or the conservative fallback for anything unknown."""
    return name if name in PROFILES else FALLBACK_PROFILE


@dataclass(frozen=True)
class Observation:
    """One measured task attempt, normalized from A/B rows, receipts and events."""

    model: str
    profile: str
    task_type: str
    solved: bool
    tokens_active: int = 0
    cost_usd: float = 0.0
    cache_read_tokens: int = 0
    total_tokens: int = 0
    turns: int = 0
    verify_verdict: str = ""
    denials_correct: int = 0
    denials_total: int = 0
    retries: int = 0
    escapes: int = 0
    regressions: int = 0


def _int(value: Any) -> int:
    return int(value) if isinstance(value, (int, float)) and not isinstance(value, bool) else 0


def _ratio(numerator: int, denominator: int) -> float | None:
    return None if denominator == 0 else round(numerator / denominator, 4)


def _delta(candidate: float | None, baseline: float | None) -> float | None:
    return None if candidate is None or baseline is None else round(candidate - baseline, 4)


def observation_from_row(row: dict[str, Any], *, profile: str) -> Observation | None:
    """Normalize one A/B runner row; ``None`` when it names no model or task type."""
    model, task_type = str(row.get("model") or ""), str(row.get("task") or "")
    if not model or not task_type:
        return None
    active = _int(row.get("tokens_active"))
    catches = _int(row.get("real_catches"))
    return Observation(
        model=model,
        profile=normalize_profile(profile),
        task_type=task_type,
        solved=bool(row.get("hidden_pass")),
        tokens_active=active,
        cost_usd=_int(row.get("cost_cents")) / 100.0,
        cache_read_tokens=_int(row.get("tokens_cache_read")),
        total_tokens=_int(row.get("tokens_total")) or active,
        turns=_int(row.get("llm_calls")),
        verify_verdict=str(row.get("verify_verdict") or ""),
        denials_correct=catches,
        denials_total=catches + _int(row.get("flaky")),
        retries=_int(row.get("retries")),
        escapes=1 if row.get("defect_escape") else 0,
        regressions=_int(row.get("post_merge_regressions")),
    )


def _metric_row(
    model: str, profile: str, task_type: str, rows: list[Observation]
) -> dict[str, Any]:
    """The AC-4 metric set for one (model, profile, task type) group."""
    solved = sum(1 for row in rows if row.solved)
    measured = [row for row in rows if row.verify_verdict in _VERDICTS]
    active = sum(row.tokens_active for row in rows)
    return {
        "model": model,
        "profile": profile,
        "task_type": task_type,
        "runs": len(rows),
        "solved": solved,
        "success_rate": _ratio(solved, len(rows)),
        "tokens_per_solved_task": round(active / solved, 2) if solved else None,
        "cost_usd": round(sum(row.cost_usd for row in rows), 4),
        "cache_hit_rate": _ratio(
            sum(row.cache_read_tokens for row in rows), sum(row.total_tokens for row in rows)
        ),
        "turns": round(sum(row.turns for row in rows) / len(rows), 2),
        "verify_pass_rate": _ratio(
            sum(1 for row in measured if row.verify_verdict == "PASS"), len(measured)
        ),
        "hook_denial_precision": _ratio(
            sum(row.denials_correct for row in rows), sum(row.denials_total for row in rows)
        ),
        "retries": sum(row.retries for row in rows),
        "escapes": sum(row.escapes for row in rows),
        "regressions": sum(row.regressions for row in rows),
    }


def aggregate(observations: Iterable[Observation]) -> list[dict[str, Any]]:
    """One metric row per (model, profile, task type), ordered deterministically."""
    groups: dict[tuple[str, str, str], list[Observation]] = {}
    for observation in observations:
        key = (observation.model, normalize_profile(observation.profile), observation.task_type)
        groups.setdefault(key, []).append(observation)
    return [_metric_row(*key, rows) for key, rows in sorted(groups.items())]


def promotion_decision(
    candidate: dict[str, Any], baseline: dict[str, Any], *, min_runs: int = MIN_COMPARISON_RUNS
) -> dict[str, Any]:
    """AC-5: promote only on a measured comparison with no success regression."""
    if candidate["runs"] < min_runs or baseline["runs"] < min_runs:
        return {"status": "experimental", "reason": f"need >= {min_runs} runs on both arms"}
    if candidate["success_rate"] < baseline["success_rate"]:
        return {"status": "experimental", "reason": "success rate regressed vs baseline"}
    token_delta = _delta(candidate["tokens_per_solved_task"], baseline["tokens_per_solved_task"])
    cost_delta = _delta(candidate["cost_usd"], baseline["cost_usd"])
    if token_delta is None and cost_delta is None:
        return {"status": "experimental", "reason": "no token or cost result measured"}
    return {
        "status": "promoted",
        "reason": "no success regression with a stated token/cost result",
        "success_delta": round(candidate["success_rate"] - baseline["success_rate"], 4),
        "tokens_per_solved_delta": token_delta,
        "cost_usd_delta": cost_delta,
    }
