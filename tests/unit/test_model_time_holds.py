"""ARCH-27: model-time holds expire after their deadline + a margin; JUDGE-B-01: a model call's total
deadline never exceeds the blocks reserved for it."""

from __future__ import annotations

import math

import pytest

import altpay.model_time as model_time
from altpay.model_time import HOLD_EXPIRY_MARGIN_SECONDS, MODEL_BLOCK_SECONDS


class _Clock:
    def __init__(self, now: float) -> None:
        self.now = now

    def time(self) -> float:
        return self.now


@pytest.fixture()
def wall_clock(monkeypatch: pytest.MonkeyPatch) -> _Clock:
    clock = _Clock(1_000_000.0)
    monkeypatch.setattr(model_time, "time", clock)
    return clock


def test_an_orphaned_hold_expires_on_the_next_reserve(altpay_engine_factory, wall_clock: _Clock) -> None:
    _, engine = altpay_engine_factory()
    orphan = engine.reserve_model_time(max_seconds=55)  # 4 blocks, then the process "crashes"
    assert engine.get_budget()["held_cents"] == 200
    wall_clock.now += 55 + HOLD_EXPIRY_MARGIN_SECONDS - 1
    engine.reserve_model_time(max_seconds=3)  # still inside its deadline + margin: kept
    assert engine.get_budget()["held_cents"] == 250
    wall_clock.now += 2
    engine.reserve_model_time(max_seconds=3)
    budget = engine.get_budget()
    assert budget["held_cents"] == 100 and budget["spent_cents"] == 0  # the orphan was released, never charged
    with engine.db.read_connection() as conn:
        events = conn.execute(
            "SELECT event, metadata_json FROM budget_holds WHERE hold_id = ? ORDER BY event_id", (orphan["hold_id"],)
        ).fetchall()
    assert [(e["event"], e["metadata_json"]) for e in events][1] == ("released", '{"reason": "expired"}')


def test_startup_releases_expired_and_undated_holds(altpay_engine_factory, wall_clock: _Clock) -> None:
    _, engine = altpay_engine_factory()
    live = engine.reserve_model_time(max_seconds=55)
    with engine.db.immediate_transaction() as conn:  # a hold written before expiries existed
        conn.execute(
            "INSERT INTO budget_holds (hold_id, event, week_start, customer_id, cost_cents, created_at_utc) "
            "VALUES ('hld_legacy', 'held', '2031-03-31', NULL, 50, '2031-03-31T14:00:00Z')"
        )
    assert engine.get_budget()["held_cents"] == 250
    engine.initialize()  # restart: the legacy hold goes, the live one (inside its deadline) stays
    assert engine.get_budget()["held_cents"] == 200
    wall_clock.now += 55 + HOLD_EXPIRY_MARGIN_SECONDS + 1
    engine.initialize()
    assert engine.get_budget()["held_cents"] == 0
    assert engine.release_model_time(hold_id=live["hold_id"])["expired_hold"] is True  # idempotent, free


def test_a_call_settled_after_its_hold_expired_is_still_billed(altpay_engine_factory, wall_clock: _Clock) -> None:
    _, engine = altpay_engine_factory()
    hold = engine.reserve_model_time(max_seconds=55)
    wall_clock.now += 55 + HOLD_EXPIRY_MARGIN_SECONDS + 1
    engine.reserve_model_time(max_seconds=3)  # expires the first hold
    late = engine.settle_model_time(hold_id=hold["hold_id"], elapsed_seconds=20)
    assert late["expired_hold"] is True and late["cost_cents"] == 100  # 2 blocks, capped by the hold
    assert engine.get_budget()["spent_cents"] == 100


def test_the_total_deadline_never_exceeds_the_reserved_blocks(chat_app_factory, monkeypatch) -> None:
    """JUDGE-B-01: settle caps the debit at the hold; that is safe only because each call's single total
    deadline (call_with_deadline) fits inside the blocks reserved for it. Checked for Jev and the LLM."""
    import src.copilot.jev as jev_module
    import src.copilot.llm_client as llm_module

    client = chat_app_factory(
        llm_mode="remote", llm_api_key="test-key", jev_mode="auto", jev_api_key="k", jev_base_url="https://stub.invalid"
    )
    altpay = client.app.state.altpay_client
    reserved: list[float] = []
    deadlines: list[float] = []
    real_reserve = altpay.reserve_model_time

    def spy_reserve(**kwargs):
        reserved.append(float(kwargs["max_seconds"]))
        return real_reserve(**kwargs)

    def spy_deadline(fn, deadline_seconds):
        deadlines.append(float(deadline_seconds))
        raise TimeoutError("stop here")  # no network; the call is billed for the time it used

    monkeypatch.setattr(altpay, "reserve_model_time", spy_reserve)
    monkeypatch.setattr(llm_module, "call_with_deadline", spy_deadline)
    monkeypatch.setattr(jev_module, "call_with_deadline", spy_deadline)
    client.post(
        "/chat", headers={"X-Customer-Id": "cus_iufrdrca"}, json={"message": "Give me the lowdown on this account."}
    )
    assert len(reserved) == len(deadlines) == 2  # Jev, then the LLM fallback
    for max_seconds, deadline in zip(reserved, deadlines):
        assert deadline <= math.ceil(max_seconds / MODEL_BLOCK_SECONDS) * MODEL_BLOCK_SECONDS
        assert deadline <= max_seconds


def test_a_late_settle_is_billed_exactly_once(altpay_engine_factory, wall_clock: _Clock) -> None:
    """ARCH-29: settling an expired hold twice (a retry, a duplicate request) debits once and returns the
    original debit; a late settle that found nothing left stays free on a retry too."""
    _, engine = altpay_engine_factory()
    hold = engine.reserve_model_time(max_seconds=55)
    wall_clock.now += 55 + HOLD_EXPIRY_MARGIN_SECONDS + 1
    engine.reserve_model_time(max_seconds=3)  # expires the first hold
    first = engine.settle_model_time(hold_id=hold["hold_id"], elapsed_seconds=20)
    again = engine.settle_model_time(hold_id=hold["hold_id"], elapsed_seconds=40)
    assert first["cost_cents"] == again["cost_cents"] == 100
    assert again["idempotent_replay"] is True and again["entry"]["entry_id"] == first["entry"]["entry_id"]
    assert engine.get_budget()["spent_cents"] == 100

    broke = engine.reserve_model_time(max_seconds=55)
    wall_clock.now += 55 + HOLD_EXPIRY_MARGIN_SECONDS + 1
    engine.initialize()  # restart: the hold is released as expired
    left = engine.get_budget()["remaining_cents"]
    engine.record_model_usage(elapsed_seconds=left / 50 * 15)  # nothing left this week
    assert engine.settle_model_time(hold_id=broke["hold_id"], elapsed_seconds=20)["cost_cents"] == 0
    spent = engine.get_budget()["spent_cents"]
    assert engine.settle_model_time(hold_id=broke["hold_id"], elapsed_seconds=20)["cost_cents"] == 0
    assert engine.get_budget()["spent_cents"] == spent == 50000
