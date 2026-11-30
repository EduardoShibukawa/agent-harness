"""Hidden grading suite for the DISCOVERY domain (CreditLedger).

Injected only after the agent finishes; the independent reference oracle below
is never visible in the agent sandbox. Fail-closed: missing ledger.py or a
raised unexpected exception results in test failure / quality 0.
"""

from __future__ import annotations

from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_EVEN

import pytest

from ledger import CreditLedger


def _rnd(val: Decimal) -> int:
    return int(val.quantize(Decimal("1"), rounding=ROUND_HALF_EVEN))


@dataclass
class _RefGrant:
    gid: str
    orig: int
    rem: int
    held: int
    exp: date
    gtype: str
    seq: int


class _RefLedger:
    """Self-contained independent reference implementation for grading."""

    def __init__(self) -> None:
        self.accts: dict[str, tuple[int, list[_RefGrant], int]] = {}

    def _acct(self, acct_id: str) -> tuple[int, list[_RefGrant], int]:
        if acct_id not in self.accts:
            raise ValueError(acct_id)
        return self.accts[acct_id]

    def _grant(self, acct_id: str, grant_id: str) -> _RefGrant:
        _, grants, _ = self._acct(acct_id)
        for g in grants:
            if g.gid == grant_id:
                return g
        raise ValueError(grant_id)

    def add_account(self, acct_id: str, rollover_cap: int) -> None:
        if not acct_id or acct_id in self.accts or rollover_cap < 0:
            raise ValueError("bad account")
        self.accts[acct_id] = (rollover_cap, [], 0)

    def grant_credits(
        self,
        acct_id: str,
        grant_id: str,
        amount: int,
        expires_on: date,
        grant_type: str = "purchased",
    ) -> None:
        cap, grants, seq = self._acct(acct_id)
        if not grant_id or any(g.gid == grant_id for g in grants) or amount < 0:
            raise ValueError("bad grant")
        if grant_type not in ("purchased", "promo"):
            raise ValueError("bad grant_type")
        credited = amount
        if grant_type == "promo":
            active_promo = sum(g.rem for g in grants if g.gtype == "promo")
            credited = min(amount, max(0, cap - active_promo))
        grants.append(_RefGrant(grant_id, credited, credited, 0, expires_on, grant_type, seq))
        self.accts[acct_id] = (cap, grants, seq + 1)

    def consume(self, acct_id: str, amount: int, on_date: date) -> int:
        _, grants, _ = self._acct(acct_id)
        if amount < 0:
            raise ValueError("negative consume")
        order = sorted(
            (g for g in grants if g.exp >= on_date and g.rem > g.held),
            key=lambda g: (0 if g.gtype == "promo" else 1, g.exp, g.seq),
        )
        left = amount
        used = 0
        for g in order:
            take = min(left, g.rem - g.held)
            g.rem -= take
            left -= take
            used += take
            if left == 0:
                break
        return used

    def dispute(self, acct_id: str, grant_id: str, hold_amount: int) -> None:
        g = self._grant(acct_id, grant_id)
        if hold_amount <= 0 or hold_amount > g.rem - g.held:
            raise ValueError("bad hold")
        g.held += hold_amount

    def resolve_dispute(self, acct_id: str, grant_id: str, uphold_customer: bool) -> None:
        g = self._grant(acct_id, grant_id)
        if g.held <= 0:
            raise ValueError("no hold")
        if uphold_customer:
            g.rem -= g.held
        g.held = 0

    def refund(self, acct_id: str, grant_id: str, percent: int) -> int:
        g = self._grant(acct_id, grant_id)
        if percent < 0 or percent > 100:
            raise ValueError("bad percent")
        want = _rnd(Decimal(g.orig) * Decimal(percent) / Decimal(100))
        claw = min(want, g.rem - g.held)
        g.rem -= claw
        return claw

    def balance(self, acct_id: str, on_date: date) -> int:
        _, grants, _ = self._acct(acct_id)
        return sum(g.rem for g in grants if g.exp >= on_date)

    def available(self, acct_id: str, on_date: date) -> int:
        _, grants, _ = self._acct(acct_id)
        return sum(g.rem - g.held for g in grants if g.exp >= on_date)


# ---------------------------------------------------------------------------
# Basic behavior & validation
# ---------------------------------------------------------------------------


def test_basic_worked_example() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", rollover_cap=500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 3, 31), grant_type="purchased")
    assert ledger.consume("a1", 300, date(2026, 3, 10)) == 300
    assert ledger.balance("a1", date(2026, 3, 10)) == 700
    assert ledger.available("a1", date(2026, 3, 10)) == 700


def test_basic_validation_errors() -> None:
    ledger = CreditLedger()
    with pytest.raises(ValueError):
        ledger.add_account("", 100)
    with pytest.raises(ValueError):
        ledger.add_account("a1", -1)
    ledger.add_account("a1", 100)
    with pytest.raises(ValueError):
        ledger.add_account("a1", 100)
    with pytest.raises(ValueError):
        ledger.balance("missing", date(2026, 1, 1))
    with pytest.raises(ValueError):
        ledger.grant_credits("a1", "g1", 100, date(2026, 2, 1), "bonus")
    with pytest.raises(ValueError):
        ledger.grant_credits("a1", "g1", -10, date(2026, 2, 1), "purchased")
    ledger.grant_credits("a1", "g1", 100, date(2026, 2, 1), "purchased")
    with pytest.raises(ValueError):
        ledger.grant_credits("a1", "g1", 50, date(2026, 2, 1), "purchased")
    with pytest.raises(ValueError):
        ledger.consume("a1", -5, date(2026, 1, 1))
    with pytest.raises(ValueError):
        ledger.dispute("a1", "g1", 0)
    with pytest.raises(ValueError):
        ledger.dispute("a1", "g1", 101)
    with pytest.raises(ValueError):
        ledger.resolve_dispute("a1", "g1", False)
    with pytest.raises(ValueError):
        ledger.refund("a1", "g1", 101)


def test_basic_multi_account_isolation() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.add_account("a2", 500)
    ledger.grant_credits("a1", "g1", 400, date(2026, 4, 1), "promo")
    ledger.grant_credits("a2", "g1", 250, date(2026, 4, 1), "promo")
    assert ledger.consume("a1", 150, date(2026, 3, 1)) == 150
    assert ledger.balance("a1", date(2026, 3, 1)) == 250
    assert ledger.balance("a2", date(2026, 3, 1)) == 250


# ---------------------------------------------------------------------------
# Rule 1: consumption_order (promo soonest-expiring before purchased, tie FIFO)
# ---------------------------------------------------------------------------


def test_grant_fifo_promo_before_purchased_even_if_purchased_expires_sooner() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 1000)
    ledger.grant_credits("a1", "pur", 500, date(2026, 2, 10), "purchased")
    ledger.grant_credits("a1", "pro", 300, date(2026, 3, 10), "promo")

    assert ledger.consume("a1", 200, date(2026, 2, 1)) == 200
    # Promo was consumed first; purchased still has full 500 -> refund 100% of pur = 500.
    assert ledger.refund("a1", "pur", 100) == 500
    assert ledger.balance("a1", date(2026, 2, 1)) == 100


def test_grant_fifo_within_promo_earliest_expiry_first() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 1000)
    ledger.grant_credits("a1", "p_late", 300, date(2026, 3, 25), "promo")
    ledger.grant_credits("a1", "p_early", 300, date(2026, 3, 5), "promo")

    assert ledger.consume("a1", 250, date(2026, 3, 1)) == 250
    # p_early only has 50 remaining; p_late still has 300.
    assert ledger.refund("a1", "p_early", 100) == 50
    assert ledger.refund("a1", "p_late", 100) == 300


def test_grant_fifo_same_type_same_expiry_insertion_order() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 1000)
    ledger.grant_credits("a1", "p1", 200, date(2026, 4, 1), "promo")
    ledger.grant_credits("a1", "p2", 200, date(2026, 4, 1), "promo")

    assert ledger.consume("a1", 150, date(2026, 3, 15)) == 150
    assert ledger.refund("a1", "p1", 100) == 50
    assert ledger.refund("a1", "p2", 100) == 200


def test_grant_fifo_within_purchased_earliest_expiry_then_insertion() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 100)
    ledger.grant_credits("a1", "u_late", 300, date(2026, 6, 1), "purchased")
    ledger.grant_credits("a1", "u_early_1", 200, date(2026, 5, 1), "purchased")
    ledger.grant_credits("a1", "u_early_2", 200, date(2026, 5, 1), "purchased")

    assert ledger.consume("a1", 250, date(2026, 4, 1)) == 250
    assert ledger.refund("a1", "u_early_1", 100) == 0
    assert ledger.refund("a1", "u_early_2", 100) == 150
    assert ledger.refund("a1", "u_late", 100) == 300


def test_grant_fifo_spillover_across_promo_and_purchased() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 1000)
    ledger.grant_credits("a1", "u1", 400, date(2026, 2, 15), "purchased")
    ledger.grant_credits("a1", "p1", 200, date(2026, 3, 1), "promo")
    ledger.grant_credits("a1", "p2", 150, date(2026, 2, 20), "promo")

    # Order: p2 (150), p1 (200), u1 (400) -> consuming 450 drains p2+p1 (350) + 100 of u1.
    assert ledger.consume("a1", 450, date(2026, 2, 1)) == 450
    assert ledger.balance("a1", date(2026, 2, 1)) == 300
    assert ledger.refund("a1", "u1", 100) == 300


# ---------------------------------------------------------------------------
# Rule 2: dispute_hold
# ---------------------------------------------------------------------------


def test_dispute_blocks_consumption_of_held_credits() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 5, 1), "purchased")
    ledger.dispute("a1", "g1", 400)

    assert ledger.balance("a1", date(2026, 4, 1)) == 1000
    assert ledger.available("a1", date(2026, 4, 1)) == 600
    assert ledger.consume("a1", 800, date(2026, 4, 1)) == 600
    assert ledger.balance("a1", date(2026, 4, 1)) == 400
    assert ledger.available("a1", date(2026, 4, 1)) == 0


def test_dispute_resolve_release_before_expiry() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 5, 10), "purchased")
    ledger.dispute("a1", "g1", 400)
    assert ledger.consume("a1", 600, date(2026, 5, 1)) == 600

    ledger.resolve_dispute("a1", "g1", uphold_customer=False)
    assert ledger.balance("a1", date(2026, 5, 5)) == 400
    assert ledger.available("a1", date(2026, 5, 5)) == 400
    assert ledger.consume("a1", 250, date(2026, 5, 5)) == 250


def test_dispute_resolve_release_after_expiry_stays_zero() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 5, 10), "purchased")
    ledger.dispute("a1", "g1", 400)
    assert ledger.consume("a1", 600, date(2026, 5, 5)) == 600

    ledger.resolve_dispute("a1", "g1", uphold_customer=False)
    assert ledger.balance("a1", date(2026, 5, 11)) == 0
    assert ledger.available("a1", date(2026, 5, 11)) == 0
    assert ledger.consume("a1", 100, date(2026, 5, 11)) == 0


def test_dispute_resolve_uphold_customer_forfeits_permanently() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 5, 10), "purchased")
    ledger.dispute("a1", "g1", 400)
    assert ledger.consume("a1", 200, date(2026, 5, 1)) == 200

    ledger.resolve_dispute("a1", "g1", uphold_customer=True)
    # 1000 - 200 consumed - 400 forfeited = 400 remaining and available.
    assert ledger.balance("a1", date(2026, 5, 2)) == 400
    assert ledger.available("a1", date(2026, 5, 2)) == 400


def test_dispute_multiple_holds_on_same_grant() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 500, date(2026, 5, 1), "purchased")
    ledger.dispute("a1", "g1", 150)
    ledger.dispute("a1", "g1", 150)
    assert ledger.available("a1", date(2026, 4, 1)) == 200
    with pytest.raises(ValueError):
        ledger.dispute("a1", "g1", 201)
    ledger.resolve_dispute("a1", "g1", uphold_customer=False)
    assert ledger.available("a1", date(2026, 4, 1)) == 500


# ---------------------------------------------------------------------------
# Rule 3: refund_clawback
# ---------------------------------------------------------------------------


def test_refund_clawback_full_and_partial_on_unspent_grant() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 6, 1), "purchased")
    assert ledger.refund("a1", "g1", 25) == 250
    assert ledger.balance("a1", date(2026, 5, 1)) == 750
    assert ledger.refund("a1", "g1", 100) == 750
    assert ledger.balance("a1", date(2026, 5, 1)) == 0


def test_refund_clawback_capped_at_remaining_unheld_never_negative() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 1000, date(2026, 6, 1), "purchased")
    assert ledger.consume("a1", 700, date(2026, 5, 1)) == 700
    ledger.dispute("a1", "g1", 100)

    # unheld remaining = 200; 50% of original 1000 = 500 -> capped at 200
    assert ledger.refund("a1", "g1", 50) == 200
    assert ledger.refund("a1", "g1", 50) == 0
    assert ledger.balance("a1", date(2026, 5, 1)) == 100
    assert ledger.available("a1", date(2026, 5, 1)) == 0


def test_refund_clawback_does_not_touch_other_grants() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 400, date(2026, 5, 1), "purchased")
    ledger.grant_credits("a1", "g2", 1000, date(2026, 6, 1), "purchased")
    assert ledger.consume("a1", 350, date(2026, 4, 1)) == 350

    assert ledger.refund("a1", "g1", 50) == 50
    assert ledger.balance("a1", date(2026, 4, 1)) == 1000


def test_refund_clawback_on_trimmed_promo_uses_credited_amount() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "p1", 300, date(2026, 5, 1), "promo")
    ledger.grant_credits("a1", "p2", 400, date(2026, 6, 1), "promo")  # trimmed to 200
    assert ledger.refund("a1", "p2", 50) == 100
    assert ledger.balance("a1", date(2026, 4, 1)) == 400


# ---------------------------------------------------------------------------
# Rule 4: rollover_cap
# ---------------------------------------------------------------------------


def test_rollover_cap_trims_excess_promo_grant() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "p1", 300, date(2026, 5, 1), "promo")
    ledger.grant_credits("a1", "p2", 400, date(2026, 6, 1), "promo")
    assert ledger.balance("a1", date(2026, 4, 1)) == 500


def test_rollover_cap_does_not_cap_purchased_grants() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "u1", 1200, date(2026, 5, 1), "purchased")
    ledger.grant_credits("a1", "p1", 400, date(2026, 5, 1), "promo")
    ledger.grant_credits("a1", "u2", 800, date(2026, 6, 1), "purchased")
    assert ledger.balance("a1", date(2026, 4, 1)) == 2400


def test_rollover_cap_freed_after_consume_or_forfeit() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "p1", 500, date(2026, 5, 1), "promo")
    assert ledger.consume("a1", 200, date(2026, 4, 1)) == 200
    ledger.grant_credits("a1", "p2", 300, date(2026, 6, 1), "promo")  # trimmed to 200
    assert ledger.balance("a1", date(2026, 4, 1)) == 500

    ledger.dispute("a1", "p1", 300)
    ledger.resolve_dispute("a1", "p1", uphold_customer=True)  # forfeits 300
    ledger.grant_credits("a1", "p3", 350, date(2026, 7, 1), "promo")  # headroom=300 -> 300
    assert ledger.balance("a1", date(2026, 4, 1)) == 500


def test_rollover_cap_zero_blocks_all_promo() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 0)
    ledger.grant_credits("a1", "p1", 500, date(2026, 5, 1), "promo")
    ledger.grant_credits("a1", "u1", 250, date(2026, 5, 1), "purchased")
    assert ledger.balance("a1", date(2026, 4, 1)) == 250


# ---------------------------------------------------------------------------
# Rule 5: expiry_boundary
# ---------------------------------------------------------------------------


def test_expiry_boundary_inclusive_on_expires_on() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 500, date(2026, 5, 10), "purchased")
    assert ledger.balance("a1", date(2026, 5, 10)) == 500
    assert ledger.available("a1", date(2026, 5, 10)) == 500
    assert ledger.consume("a1", 120, date(2026, 5, 10)) == 120
    assert ledger.balance("a1", date(2026, 5, 10)) == 380


def test_expiry_boundary_expired_day_after() -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", 500, date(2026, 5, 10), "purchased")
    assert ledger.balance("a1", date(2026, 5, 11)) == 0
    assert ledger.available("a1", date(2026, 5, 11)) == 0
    assert ledger.consume("a1", 100, date(2026, 5, 11)) == 0


# ---------------------------------------------------------------------------
# Rounding & independent reference parity
# ---------------------------------------------------------------------------


@pytest.mark.parametrize(
    ("orig", "pct", "want"),
    [
        (105, 10, 10),  # 10.5 -> 10 (even)
        (115, 10, 12),  # 11.5 -> 12 (even)
        (25, 50, 12),  # 12.5 -> 12 (even)
        (35, 50, 18),  # 17.5 -> 18 (even)
        (99, 1, 1),  # 0.99 -> 1
        (50, 1, 0),  # 0.5 -> 0 (even)
    ],
)
def test_rounding_bankers_half_even_on_refund(orig: int, pct: int, want: int) -> None:
    ledger = CreditLedger()
    ledger.add_account("a1", 500)
    ledger.grant_credits("a1", "g1", orig, date(2026, 6, 1), "purchased")
    assert ledger.refund("a1", "g1", pct) == want


def test_composition_reference_parity_matrix() -> None:
    """Multi-rule stateful sequence checked step-by-step against _RefLedger."""
    dut = CreditLedger()
    ref = _RefLedger()

    ops = [
        ("add_account", ("acct", 600)),
        ("grant_credits", ("acct", "u1", 700, date(2026, 3, 15), "purchased")),
        ("grant_credits", ("acct", "p1", 400, date(2026, 4, 1), "promo")),
        ("grant_credits", ("acct", "p2", 350, date(2026, 3, 20), "promo")),  # trimmed to 200
        ("dispute", ("acct", "u1", 300)),
        ("consume", ("acct", 500, date(2026, 3, 15))),  # p2(200) + p1(300)
        ("refund", ("acct", "p1", 55)),  # 400*55/100=220 -> capped at 100
        ("refund", ("acct", "u1", 15)),  # 700*15/100=105 -> u1 rem=595, held=300
        ("resolve_dispute", ("acct", "u1", False)),  # released, but expires after 2026-03-15
        ("grant_credits", ("acct", "p3", 700, date(2026, 5, 1), "promo")),  # trimmed to 600
        ("consume", ("acct", 150, date(2026, 3, 16))),  # u1 expired; draws from p3
    ]

    for op, args in ops:
        assert getattr(dut, op)(*args) == getattr(ref, op)(*args)
        for probe_date in (date(2026, 3, 15), date(2026, 3, 16), date(2026, 4, 1), date(2026, 5, 2)):
            assert dut.balance("acct", probe_date) == ref.balance("acct", probe_date)
            assert dut.available("acct", probe_date) == ref.available("acct", probe_date)
