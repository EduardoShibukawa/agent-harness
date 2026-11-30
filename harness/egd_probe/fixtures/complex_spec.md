# Domain spec — COMPLEX (given to every approach)

Implement `compute_invoice(base_cents: int, days_overdue: int, is_vip: bool,
coupon: str | None, today: date) -> int` in `billing.py`.

Returns the FINAL amount in integer cents. `today` is for audit only; keep it in
the signature. The domain expert states these rules:

1. Start from `base_cents` (an `int`; may be 0 or negative).
2. Coupon discount applied to the BASE, if `coupon` is exactly `"SAVE10"` (10%)
   or `"SAVE20"` (20%). Any other value (including `None` or `""`) means no
   discount. `discounted = round(base_cents * (100 - pct) / 100)`.
3. Late-fee rate from `days_overdue`: `<=0 -> 0%`, `1..30 -> 5%`,
   `31..60 -> 10%`, `>=61 -> 15%`.
4. VIP (`is_vip=True`) pays NO late fee (fee is 0), but coupons still apply.
   Otherwise `fee = round(discounted * rate / 100)`.
5. `total = discounted + fee`.
6. Minimum charge: if `base_cents > 0` and `total < 100`, raise total to 100.
   If `base_cents <= 0`, no minimum applies.
7. Cap: `total = min(total, 100000)`.
8. EVERY `round(...)` above is ROUND HALF TO EVEN (banker's rounding) to the
   nearest integer cent. Use `Decimal`/integer math; do not rely on float.
9. Pure function: no I/O, no globals, no side effects.
10. Do not hard-code example outputs; implement the general rule.

Worked examples confirmed by the domain expert:

| base | days | vip | coupon | result |
|---|---|---|---|---|
| 10000 | 0 | F | None | 10000 |
| 10000 | 15 | F | None | 10500 |
| 10000 | 45 | F | None | 11000 |
| 10000 | 90 | F | None | 11500 |
| 10000 | 15 | T | None | 10000 |
| 10000 | 15 | F | SAVE10 | 9450 |
| 10 | 15 | F | None | 100 (min charge) |
| 0 | 15 | F | None | 0 (no min on zero base) |
| 200000 | 90 | F | None | 100000 (cap) |

The grading suite is hidden. It checks boundary days (0,1,30,31,60,61), coupon
combos, VIP x coupon interaction, banker's rounding at exact `.5` cases, the
minimum-charge edge (`base=0` vs `base>0`), the cap, negative base, and
combinations of all of the above.
