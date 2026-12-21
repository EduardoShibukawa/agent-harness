"""SPEC-H59 T04 — AC-4 metric aggregation and the AC-5 promotion gate."""

from __future__ import annotations

import random
from typing import Any

import pytest

from hkit_data.profile_metrics import (
    Observation,
    aggregate,
    normalize_profile,
    observation_from_row,
    promotion_decision,
)


def _obs(**fields: Any) -> Observation:
    base = {"model": "m1", "profile": "middle", "task_type": "s", "solved": True}
    return Observation(**{**base, **fields})


def _metric(**fields: Any) -> dict[str, Any]:
    base = {"runs": 10, "success_rate": 0.8, "tokens_per_solved_task": 1000.0, "cost_usd": 1.0}
    return {**base, "cache_hit_rate": 0.5, "turns": 3.0, "verify_pass_rate": 0.9, **fields}


# SPEC-H59:AC-4
def test_aggregate_groups_and_reports_the_metric_set() -> None:
    """AC-4: one full metric row per model x profile x task type."""
    rows = [
        _obs(tokens_active=100, total_tokens=200, cache_read_tokens=50, turns=2, cost_usd=0.1),
        _obs(solved=False, tokens_active=100, total_tokens=200, cache_read_tokens=150),
        _obs(profile="local", tokens_active=10),
        _obs(task_type="z", solved=False),
    ]
    groups = aggregate(rows)
    assert [tuple(g[k] for k in ("model", "profile", "task_type")) for g in groups] == [
        ("m1", "local", "s"),
        ("m1", "middle", "s"),
        ("m1", "middle", "z"),
    ]
    middle = groups[1]
    assert middle["runs"] == 2 and middle["success_rate"] == 0.5
    assert middle["tokens_per_solved_task"] == 200.0
    assert (middle["cost_usd"], middle["cache_hit_rate"], middle["turns"]) == (0.1, 0.5, 1.0)
    assert groups[2]["tokens_per_solved_task"] is None and groups[2]["cache_hit_rate"] is None
    assert normalize_profile("expert") == normalize_profile(None) == "local"
    assert normalize_profile("frontier") == "frontier"


def test_verify_rate_and_denial_precision_are_measured() -> None:
    """AC-4: verify PASS rate and hook-denial precision, unmeasured rows excluded."""
    rows = [
        _obs(verify_verdict="PASS", denials_correct=3, denials_total=4),
        _obs(solved=False, verify_verdict="FAIL", denials_correct=1, denials_total=2),
        _obs(verify_verdict=""),
    ]
    row = aggregate(rows)[0]
    assert row["verify_pass_rate"] == 0.5
    assert row["hook_denial_precision"] == 0.6667


@pytest.mark.parametrize(
    ("candidate", "baseline", "reason"),
    [
        (_metric(runs=4), _metric(runs=10), "runs"),
        (
            _metric(success_rate=0.7, tokens_per_solved_task=500.0),
            _metric(success_rate=0.9),
            "regressed",
        ),
        (
            _metric(tokens_per_solved_task=None, cost_usd=None),
            _metric(cost_usd=None),
            "no token or cost",
        ),
    ],
)
def test_promotion_blocks_until_proven(
    candidate: dict[str, Any], baseline: dict[str, Any], reason: str
) -> None:
    """AC-5: under-sampled, regressing or unmeasured comparisons stay experimental."""
    verdict = promotion_decision(candidate, baseline)
    assert verdict["status"] == "experimental" and reason in verdict["reason"]


# SPEC-H59:AC-5
def test_promotion_accepts_measured_no_regression() -> None:
    """AC-5: no regression plus a measured result promotes and states the deltas."""
    verdict = promotion_decision(
        _metric(success_rate=0.8, tokens_per_solved_task=800.0, cost_usd=0.5),
        _metric(success_rate=0.8, tokens_per_solved_task=1000.0, cost_usd=1.0),
    )
    assert verdict["status"] == "promoted"
    assert verdict["success_delta"] == 0.0
    assert (verdict["tokens_per_solved_delta"], verdict["cost_usd_delta"]) == (-200.0, -0.5)


def test_observation_from_row_consumes_ab_runner_fields() -> None:
    """AC-4: A/B runner rows map into observations, requiring a model and task type."""
    assert observation_from_row({"model": "m1"}, profile="local") is None
    row = observation_from_row(
        {"model": "m1", "task": "m", "hidden_pass": True, "tokens_active": 5, "cost_cents": 250},
        profile="bogus",
    )
    assert row is not None and row.profile == "local" and row.solved and row.cost_usd == 2.5


def test_promotion_property_never_promotes_a_success_regression() -> None:
    """AC-5: fixed-seed property — no promoted verdict has a success regression."""
    rng = random.Random(7)
    for _ in range(200):
        candidate = _metric(success_rate=rng.random(), tokens_per_solved_task=rng.uniform(0, 2000))
        baseline = _metric(success_rate=rng.random())
        if promotion_decision(candidate, baseline)["status"] == "promoted":
            assert candidate["success_rate"] >= baseline["success_rate"]
