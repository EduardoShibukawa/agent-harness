# Domain spec — FEATURE (given to every approach)

Implement a subscription-billing engine in `billing.py`. You may split the
implementation across extra modules, but `billing.py` must expose exactly this
public API (the hidden grader imports only from `billing.py`):

```
class BillingEngine:
    def add_plan(self, plan_id: str, price_cents: int, interval: str) -> None
        # interval is "monthly" or "yearly"
    def add_coupon(self, code: str, percent: int, first_only: bool) -> None
    def subscribe(self, sub_id: str, plan_id: str, start: date) -> None
    def change_plan(self, sub_id: str, plan_id: str, effective: date) -> int
        # returns the proration CREDIT in cents (positive int)
    def apply_coupon(self, sub_id: str, code: str) -> None
    def mark_payment(self, sub_id: str, ok: bool) -> None
    def renew(self, sub_id: str, key: str, today: date) -> dict
        # returns {"amount": int, "status": str, "next": date}
    def state(self, sub_id: str) -> str        # "active" | "past_due" | "canceled"
    def anchor_day(self, sub_id: str) -> int   # original day-of-month anchor

def next_date(anchor: date, n: int) -> date
    # n-th renewal date from the subscription anchor; n>=1 (define n=0 = anchor)
```

`today` params are for the ledger only. Use `Decimal`/integer math with
ROUND_HALF_EVEN for every `round`. Pure logic: no I/O, no globals, no network.

## Rule 1 — ANCHOR-DAY RECURRENCE (the main trap)
`next_date(anchor, n)` keeps the original day-of-month anchor, clipping only
when that day does not exist in the target month; it never drifts. Monthly
target month = `anchor.month - 1 + n`; yearly target year = `anchor.year + n`.
Examples confirmed by the domain expert:

| anchor | n=1 | n=2 | n=3 | n=12 |
|---|---|---|---|---|
| 2026-01-31 monthly | 2026-02-28 | 2026-03-31 | 2026-04-30 | 2026-12-31 |
| 2024-01-31 monthly (leap) | 2024-02-29 | 2024-03-31 | 2024-04-30 | 2024-12-31 |
| 2026-01-15 monthly | 2026-02-15 | 2026-03-15 | 2026-04-15 | 2026-12-15 |
| 2024-02-29 yearly | 2025-02-28 | 2026-02-28 | 2027-02-28 | 2036-02-29 |

`min(anchor.day, days_in_month(target))` for every n — recompute from `anchor`,
do NOT clamp cumulatively from the previous result.

## Rule 2 — COUPONS
`add_coupon(code, percent, first_only)`. `apply_coupon` attaches it. Discount
applies to plan price: `round(price*(100-percent)/100)`. If `first_only=True`,
it applies ONLY to the first successful renewal of that subscription; later
renewals use full price. Unknown coupon codes are ignored. Re-applying a coupon
replaces the previous one.

## Rule 3 — LATE FEE + STATE
`mark_payment(sub_id, False)` sets state `past_due`. `mark_payment(sub_id, True)`
sets it back to `active`. When `renew` runs on a `past_due` subscription, add a
10% late fee on the (possibly discounted) price, then set state `active`.
`renew` on `canceled` is ignored (returns `{"amount":0,"status":"canceled","next":...}`).

## Rule 4 — IDEMPOTENCY
`renew(sub_id, key, today)` is idempotent per `(sub_id, key)`: the same key
returns the EXACT same dict and charges nothing new. Each successful NEW renew
advances the renewal counter used by `next_date` (the first successful renew
uses n=1 for the `next` date, computed from the subscription anchor). A key
first seen on `past_due` is remembered with its computed result even though the
fee applied; repeating it must not re-charge.

## Rule 5 — PRORATION
`change_plan(sub_id, new_plan_id, effective)` returns the credit for unused days
of the OLD plan in the current cycle: `credit = round(old_price *
unused / cycle_days)`, where `cycle_days = (next_date(anchor, k) -
cycle_start).days`, `cycle_start` is the last renewal date (or `start` if none),
`k` is the number of completed renewals + 1, and `unused = (next_date(anchor,k)
- effective).days`. The subscription then uses the new plan going forward;
`anchor_day()` stays the original anchor. For a `monthly` plan the cycle is one
month; for `yearly` it is one year. Concretely, if subscribed on 2026-01-31 with
the `pro` plan (10000) and `change_plan("s1","basic", date(2026,2,10))` is called
before any renewal: `cycle_start=2026-01-31`, `k=1`, `next=2026-02-28`,
`cycle_days=28`, `unused=(2026-02-28 - 2026-02-10).days=18`,
`credit=round(10000*18/28)=6429`. After this call the subscription uses `basic`;
its next renewal amount is based on `basic` (5000), not `pro`.

## Worked example (full sequence, domain expert confirmed)

```
e = BillingEngine()
e.add_plan("pro", 10000, "monthly")
e.add_plan("basic", 5000, "monthly")
e.add_coupon("WELCOME", 10, first_only=True)
e.subscribe("s1", "pro", date(2026,1,31))      # anchor_day == 31
e.apply_coupon("s1", "WELCOME")
e.renew("s1", "r1", date(2026,2,28))           # 9000, active, next=2026-02-28
e.renew("s1", "r1", date(2026,2,28))           # SAME dict (idempotent), no new charge
e.mark_payment("s1", False)                    # past_due
e.renew("s1", "r2", date(2026,3,31))           # 10000 + 10% fee = 11000, active, next=2026-03-31
e.renew("s1", "r3", date(2026,4,30))           # 10000, active (no coupon now), next=2026-04-30
# state transitions: subscribe -> active; mark_payment(False) -> past_due;
# mark_payment(True) -> active; a renew on past_due (new key) -> active.
# There is no public "cancel" method: "canceled" is only returned by renew on an
# unknown subscription id. For unknown sub_id, renew returns
# {"amount":0,"status":"canceled","next":today} and state() returns "canceled".
assert next_date(date(2026,1,31), 2) == date(2026,3,31)   # NOT 2026-02-28 + 1 month
```

NOTE the trap: after clamping Jan 31 -> Feb 28, the next renewal must return to
Mar 31, NOT drift to Mar 28. The grader checks this and many other combinations
not shown here.
