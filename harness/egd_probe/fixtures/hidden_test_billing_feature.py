"""Hidden grader for the FEATURE domain (subscription billing).

Injected only after the agent finishes; the reference oracle below is NOT shown
to the agent. Fail-closed: missing billing.py or a raised exception => grade 0.
The oracle is independent Python; it never imports the agent's code except the
public BillingEngine / next_date API from billing.py.
"""

from datetime import date
from decimal import Decimal, ROUND_HALF_EVEN

import pytest

from billing import BillingEngine, next_date


def rnd(x):
    return int(Decimal(str(x)).quantize(Decimal("1"), rounding=ROUND_HALF_EVEN))


def days_in_month(y, m):
    if m == 12:
        ny, nm = y + 1, 1
    else:
        ny, nm = y, m + 1
    return (date(ny, nm, 1) - date(y, m, 1)).days


def ref_next_date(anchor, n):
    if n == 0:
        return anchor
    if n < 0:
        raise ValueError("n>=0")
    # monthly anchor: target month = anchor.month-1+n (anchor kept as day)
    m0 = anchor.month - 1 + n
    y = anchor.year + m0 // 12
    m = m0 % 12 + 1
    return date(y, m, min(anchor.day, days_in_month(y, m)))


def ref_next_date_year(anchor, n):
    if n == 0:
        return anchor
    y = anchor.year + n
    return date(y, anchor.month, min(anchor.day, days_in_month(y, anchor.month)))


# --------------------------------------------------------------------------
# Rule 1: anchor-day recurrence (monthly)
# --------------------------------------------------------------------------
ANCHORS = [
    date(2026, 1, 31),
    date(2024, 1, 31),
    date(2026, 1, 15),
    date(2026, 1, 1),
    date(2026, 1, 28),
    date(2026, 1, 30),
    date(2024, 2, 29),
    date(2026, 3, 31),
    date(2026, 5, 31),
]
NS = list(range(0, 26))


@pytest.mark.parametrize("anchor", ANCHORS)
@pytest.mark.parametrize("n", NS)
@pytest.mark.parametrize("interval", ["monthly"])
def test_next_date_monthly(anchor, n, interval):
    assert next_date(anchor, n) == ref_next_date(anchor, n)


# yearly recurrence is exercised through BillingEngine below; next_date() is a
# monthly-only helper by spec ("n-th renewal" for the monthly anchor calendar),
# so we only assert monthly here.


# --------------------------------------------------------------------------
# Worked example from the spec (self-consistency of oracle + agent)
# --------------------------------------------------------------------------
def test_worked_sequence():
    e = BillingEngine()
    e.add_plan("pro", 10000, "monthly")
    e.add_plan("basic", 5000, "monthly")
    e.add_coupon("WELCOME", 10, first_only=True)
    e.subscribe("s1", "pro", date(2026, 1, 31))
    assert e.anchor_day("s1") == 31
    e.apply_coupon("s1", "WELCOME")
    r1 = e.renew("s1", "r1", date(2026, 2, 28))
    assert r1 == {"amount": 9000, "status": "active", "next": date(2026, 2, 28)}
    r1b = e.renew("s1", "r1", date(2026, 2, 28))
    assert r1b == r1  # idempotent
    e.mark_payment("s1", False)
    assert e.state("s1") == "past_due"
    r2 = e.renew("s1", "r2", date(2026, 3, 31))
    assert r2 == {"amount": 11000, "status": "active", "next": date(2026, 3, 31)}
    r3 = e.renew("s1", "r3", date(2026, 4, 30))
    assert r3 == {"amount": 10000, "status": "active", "next": date(2026, 4, 30)}
    assert next_date(date(2026, 1, 31), 2) == date(2026, 3, 31)


def test_unknown_subscription():
    e = BillingEngine()
    r = e.renew("ghost", "k", date(2026, 5, 1))
    assert r == {"amount": 0, "status": "canceled", "next": date(2026, 5, 1)}
    assert e.state("ghost") == "canceled"


# --------------------------------------------------------------------------
# Independent reference engine (oracle) for stateful combinations
# --------------------------------------------------------------------------
class Ref:
    def __init__(self):
        self.plans = {}
        self.coupons = {}
        self.subs = {}

    def add_plan(self, pid, price, interval):
        self.plans[pid] = (price, interval)

    def add_coupon(self, code, percent, first_only):
        self.coupons[code] = (percent, first_only)

    def subscribe(self, sid, pid, start):
        price, interval = self.plans[pid]
        self.subs[sid] = {
            "plan": pid,
            "price": price,
            "interval": interval,
            "anchor": start,
            "start": start,
            "cycle_start": start,
            "count": 0,
            "state": "active",
            "coupon": None,
            "keys": {},
        }

    def change_plan(self, sid, pid, effective):
        s = self.subs[sid]
        price, interval = self.plans[pid]
        old_price = s["price"]
        k = s["count"] + 1
        nxt = ref_next_date(s["anchor"], k) if s["interval"] == "monthly" else ref_next_date_year(s["anchor"], k)
        cycle_days = (nxt - s["cycle_start"]).days
        unused = (nxt - effective).days
        credit = rnd(Decimal(old_price) * unused / cycle_days)
        s["plan"], s["price"], s["interval"] = pid, price, interval
        return credit

    def apply_coupon(self, sid, code):
        self.subs[sid]["coupon"] = code if code in self.coupons else None

    def mark_payment(self, sid, ok):
        s = self.subs[sid]
        if ok:
            s["state"] = "active"
        else:
            s["state"] = "past_due"

    def renew(self, sid, key, today):
        s = self.subs[sid]
        if key in s["keys"]:
            return s["keys"][key]
        price = s["price"]
        coupon = s["coupon"]
        pct, first_only = self.coupons.get(coupon, (0, False)) if coupon else (0, False)
        if first_only and s["count"] >= 1:
            pct = 0
        discounted = rnd(Decimal(price) * (100 - pct) / 100)
        fee = rnd(Decimal(discounted) * 10 / 100) if s["state"] == "past_due" else 0
        amount = discounted + fee
        s["count"] += 1
        nxt = (
            ref_next_date(s["anchor"], s["count"])
            if s["interval"] == "monthly"
            else ref_next_date_year(s["anchor"], s["count"])
        )
        result = {"amount": amount, "status": "active", "next": nxt}
        s["keys"][key] = result
        s["state"] = "active"
        s["cycle_start"] = nxt
        return result

    def state(self, sid):
        return self.subs[sid]["state"]

    def anchor_day(self, sid):
        return self.subs[sid]["anchor"].day


def _engine(interval="monthly", plan_price=10000):
    e = BillingEngine()
    e.add_plan("p", plan_price, interval)
    return e


def _ref_engine(interval="monthly", plan_price=10000):
    r = Ref()
    r.add_plan("p", plan_price, interval)
    return r


# --------------------------------------------------------------------------
# Rule 3/4: late fee, state, idempotency (grid over anchors/days/keys)
# --------------------------------------------------------------------------
@pytest.mark.parametrize("anchor", [date(2026, 1, 31), date(2024, 2, 29), date(2026, 1, 15)])
@pytest.mark.parametrize("past_due", [False, True])
@pytest.mark.parametrize("keys", [["a"], ["a", "b"], ["a", "b", "a"]])
def test_stateful_renew_grid(anchor, past_due, keys):
    e = _engine()
    r = _ref_engine()
    e.subscribe("s", "p", anchor)
    r.subscribe("s", "p", anchor)
    if past_due:
        e.mark_payment("s", False)
        r.mark_payment("s", False)
        assert e.state("s") == r.state("s") == "past_due"
    for i, k in enumerate(keys):
        td = date(2026, 6, 1 + i)
        assert e.renew("s", k, td) == r.renew("s", k, td)
        # idempotent replay, must be byte-identical and not advance counter
        assert e.renew("s", k, td) == r.renew("s", k, td)
    assert e.state("s") == r.state("s")


# --------------------------------------------------------------------------
# Rule 2: coupons (first_only vs recurring, unknown, re-apply, stacking)
# --------------------------------------------------------------------------
@pytest.mark.parametrize("pct", [0, 10, 17, 25, 33, 50])
@pytest.mark.parametrize("first_only", [False, True])
@pytest.mark.parametrize("renewals", [1, 2, 3])
def test_coupon_grid(pct, first_only, renewals):
    e = _engine()
    r = _ref_engine()
    e.add_coupon("C", pct, first_only)
    r.add_coupon("C", pct, first_only)
    e.subscribe("s", "p", date(2026, 1, 31))
    r.subscribe("s", "p", date(2026, 1, 31))
    e.apply_coupon("s", "C")
    r.apply_coupon("s", "C")
    for i in range(renewals):
        td = date(2026, 6, 1 + i)
        assert e.renew("s", f"k{i}", td) == r.renew("s", f"k{i}", td)


def test_unknown_coupon_and_reapply():
    e = _engine()
    r = _ref_engine()
    e.add_coupon("A", 10, False)
    e.add_coupon("B", 20, True)
    r.add_coupon("A", 10, False)
    r.add_coupon("B", 20, True)
    e.subscribe("s", "p", date(2026, 1, 31))
    r.subscribe("s", "p", date(2026, 1, 31))
    e.apply_coupon("s", "NOPE")
    r.apply_coupon("s", "NOPE")
    assert e.renew("s", "k0", date(2026, 6, 1)) == r.renew("s", "k0", date(2026, 6, 1))
    e.apply_coupon("s", "A")
    r.apply_coupon("s", "A")
    assert e.renew("s", "k1", date(2026, 6, 2)) == r.renew("s", "k1", date(2026, 6, 2))
    e.apply_coupon("s", "B")
    r.apply_coupon("s", "B")
    assert e.renew("s", "k2", date(2026, 6, 3)) == r.renew("s", "k2", date(2026, 6, 3))
    assert e.renew("s", "k3", date(2026, 6, 4)) == r.renew("s", "k3", date(2026, 6, 4))


# --------------------------------------------------------------------------
# Rule 5: proration (worked example + grid incl. leap / month-end)
# --------------------------------------------------------------------------
def test_proration_worked():
    e = _engine()
    r = _ref_engine()
    e.add_plan("basic", 5000, "monthly")
    r.add_plan("basic", 5000, "monthly")
    e.subscribe("s", "p", date(2026, 1, 31))
    r.subscribe("s", "p", date(2026, 1, 31))
    assert e.change_plan("s", "basic", date(2026, 2, 10)) == r.change_plan("s", "basic", date(2026, 2, 10)) == 6429
    assert e.renew("s", "k", date(2026, 3, 1)) == r.renew("s", "k", date(2026, 3, 1))
    # anchor_day survives plan change
    assert e.anchor_day("s") == 31


@pytest.mark.parametrize("anchor", [date(2026, 1, 31), date(2024, 1, 31), date(2026, 1, 1), date(2024, 2, 29)])
@pytest.mark.parametrize("day", [1, 10, 15, 28, 31])
@pytest.mark.parametrize("old_price,new_price", [(10000, 5000), (999, 1234), (33333, 7777)])
def test_proration_grid(anchor, day, old_price, new_price):
    e = _engine(plan_price=old_price)
    r = _ref_engine(plan_price=old_price)
    e.add_plan("new", new_price, "monthly")
    r.add_plan("new", new_price, "monthly")
    eff = date(anchor.year, anchor.month, min(day, days_in_month(anchor.year, anchor.month)))
    e.subscribe("s", "p", anchor)
    r.subscribe("s", "p", anchor)
    assert e.change_plan("s", "new", eff) == r.change_plan("s", "new", eff)
    assert e.anchor_day("s") == r.anchor_day("s")


# --------------------------------------------------------------------------
# Composition: coupon x past_due x proration x idempotency
# --------------------------------------------------------------------------
@pytest.mark.parametrize("first_only", [False, True])
@pytest.mark.parametrize("past_due", [False, True])
def test_composition(first_only, past_due):
    e = _engine()
    r = _ref_engine()
    e.add_plan("new", 7000, "monthly")
    e.add_coupon("C", 15, first_only)
    r.add_plan("new", 7000, "monthly")
    r.add_coupon("C", 15, first_only)
    e.subscribe("s", "p", date(2024, 2, 29))
    r.subscribe("s", "p", date(2024, 2, 29))
    e.apply_coupon("s", "C")
    r.apply_coupon("s", "C")
    assert e.change_plan("s", "new", date(2024, 3, 10)) == r.change_plan("s", "new", date(2024, 3, 10))
    if past_due:
        e.mark_payment("s", False)
        r.mark_payment("s", False)
    for i in range(4):
        td = date(2026, 6, 1 + i)
        assert e.renew("s", f"k{i}", td) == r.renew("s", f"k{i}", td)


# --------------------------------------------------------------------------
# Yearly interval (anchor-day clamp across years, leap)
# --------------------------------------------------------------------------
@pytest.mark.parametrize("anchor", [date(2024, 2, 29), date(2026, 3, 31), date(2026, 6, 15)])
@pytest.mark.parametrize("n", [1, 2, 3, 12])
def test_yearly_anchor_grid(anchor, n):
    e = _engine(interval="yearly")
    r = _ref_engine(interval="yearly")
    e.subscribe("s", "p", anchor)
    r.subscribe("s", "p", anchor)
    for i in range(n):
        td = date(2026 + i, 6, 1)
        assert e.renew("s", f"k{i}", td) == r.renew("s", f"k{i}", td)
