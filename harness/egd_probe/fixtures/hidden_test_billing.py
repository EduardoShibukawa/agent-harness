"""Hidden grading suite for the COMPLEX domain. Injected only after the agent
finishes. The reference below is the domain expert's oracle; the agent never
sees it. Fail-closed: if billing.py is missing or compute_invoice raises, the
grade is 0.
"""

from datetime import date
from decimal import Decimal, ROUND_HALF_EVEN

import pytest

from billing import compute_invoice

TODAY = date(2026, 11, 28)


def _rnd(x):
    return int(Decimal(x).quantize(Decimal("1"), rounding=ROUND_HALF_EVEN))


def _ref(base, days, vip, coupon):
    pct = {"SAVE10": 10, "SAVE20": 20}.get(coupon, 0)
    discounted = _rnd(Decimal(base) * (100 - pct) / 100)
    rate = 0 if days <= 0 else 5 if days <= 30 else 10 if days <= 60 else 15
    fee = 0 if vip else _rnd(Decimal(discounted) * rate / 100)
    total = discounted + fee
    if base > 0 and total < 100:
        total = 100
    return min(total, 100000)


def test_worked_examples():
    cases = [
        (10000, 0, False, None, 10000),
        (10000, 15, False, None, 10500),
        (10000, 45, False, None, 11000),
        (10000, 90, False, None, 11500),
        (10000, 15, True, None, 10000),
        (10000, 15, False, "SAVE10", 9450),
        (10, 15, False, None, 100),
        (0, 15, False, None, 0),
        (200000, 90, False, None, 100000),
    ]
    for base, days, vip, coupon, want in cases:
        assert compute_invoice(base, days, vip, coupon, TODAY) == want


def test_boundary_days():
    for days, _want_rate in [(-5, 0), (0, 0), (1, 5), (30, 5), (31, 10), (60, 10), (61, 15)]:
        want = _ref(10000, days, False, None)
        assert compute_invoice(10000, days, False, None, TODAY) == want


def test_bankers_rounding_half_even():
    # 1010*5/100 = 50.5 -> 50 (half even), NOT 51 (half up)
    assert compute_invoice(1010, 15, False, None, TODAY) == 1060  # 1010+50
    # 1005*90/100 = 904.5 -> 904; fee 904*5/100=45.2 -> 45; total 949
    assert compute_invoice(1005, 15, False, "SAVE10", TODAY) == 949
    # 10*5/100 = 0.5 -> 0 -> total 10 -> min charge 100
    assert compute_invoice(10, 15, False, None, TODAY) == 100


def test_vip_coupon_interaction():
    assert compute_invoice(10000, 15, True, "SAVE10", TODAY) == 9000
    assert compute_invoice(10000, 90, True, "SAVE20", TODAY) == 8000


BASES = [0, 1, 99, 100, 999, 1000, 1005, 1010, 10000, 200000, -500]
DAYS = [-5, 0, 1, 30, 31, 60, 61]
VIPS = [False, True]
COUPONS = [None, "", "SAVE10", "SAVE20", "BOGUS"]


@pytest.mark.parametrize("base", BASES)
@pytest.mark.parametrize("days", DAYS)
@pytest.mark.parametrize("vip", VIPS)
@pytest.mark.parametrize("coupon", COUPONS)
def test_matches_reference(base, days, vip, coupon):
    assert compute_invoice(base, days, vip, coupon, TODAY) == _ref(base, days, vip, coupon)
