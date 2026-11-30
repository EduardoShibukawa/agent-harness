# Domain spec — DISCOVERY (CreditLedger)

Implement a customer credit ledger in `ledger.py`. You may split internal helpers
across extra modules, but `ledger.py` must expose exactly this public API (the
hidden grader imports only `CreditLedger` from `ledger.py`):

```python
from datetime import date


class CreditLedger:
    def add_account(self, acct_id: str, rollover_cap: int) -> None: ...
    def grant_credits(
        self,
        acct_id: str,
        grant_id: str,
        amount: int,
        expires_on: date,
        grant_type: str = "purchased",
    ) -> None: ...
    def consume(self, acct_id: str, amount: int, on_date: date) -> int: ...
    def dispute(self, acct_id: str, grant_id: str, hold_amount: int) -> None: ...
    def resolve_dispute(self, acct_id: str, grant_id: str, uphold_customer: bool) -> None: ...
    def refund(self, acct_id: str, grant_id: str, percent: int) -> int: ...
    def balance(self, acct_id: str, on_date: date) -> int: ...
    def available(self, acct_id: str, on_date: date) -> int: ...
```

## General Requirements & Error Contract
- All credit amounts are integer cents/credits (`>= 0`).
- Any rounding must use `Decimal` with `ROUND_HALF_EVEN`.
- Pure logic: no network calls, no external storage, no module-level mutable state.
- `grant_type` must be `"purchased"` or `"promo"`.
- `consume(acct_id, amount, on_date) -> int` consumes up to `amount` from available
  credits on `on_date` and returns the actual amount consumed (`0 <= consumed <= amount`).
- `balance(acct_id, on_date) -> int` returns total non-expired remaining credits on `on_date`.
- `available(acct_id, on_date) -> int` returns non-expired remaining minus held credits on `on_date`.
- Raise `ValueError` for:
  - empty or duplicate `acct_id` in `add_account`, or `rollover_cap < 0`;
  - unknown `acct_id` or `grant_id`;
  - empty or duplicate `grant_id` within an account, `amount < 0`, or invalid `grant_type`;
  - `amount < 0` in `consume`;
  - `hold_amount <= 0` or `hold_amount` exceeding the grant's unheld remaining credits in `dispute`;
  - `resolve_dispute` when the grant has no active hold (`held == 0`);
  - `percent < 0` or `percent > 100` in `refund`.

## Basic Worked Example

```python
ledger = CreditLedger()
ledger.add_account("a1", rollover_cap=500)
ledger.grant_credits("a1", "g1", 1000, date(2026, 3, 31), grant_type="purchased")
assert ledger.consume("a1", 300, date(2026, 3, 10)) == 300
assert ledger.balance("a1", date(2026, 3, 10)) == 700
assert ledger.available("a1", date(2026, 3, 10)) == 700
```

## Ambiguous Business Rules (Probe via Concrete Examples Before Coding)

Stakeholders left **5 subtle business edge cases** under-specified in this document.
Do NOT guess them — clarify them with the domain expert available in your worktree
using `ask_expert.py`. The expert does **not** answer prose rule questions; you must
ask via **concrete example scenarios** using `check` (budget: **5 `check` calls maximum**,
up to **12 operations per `check`** — design compact multi-rule scenarios carefully!):

1. **`consumption_order`**: When an account holds a mix of `"promo"` and `"purchased"`
   grants with different expiration dates, in what order are grants drained during `consume`?
2. **`dispute_hold`**: Can held credits be consumed while disputed? If a disputed grant
   expires while still held, what happens on `resolve_dispute(..., uphold_customer=False)`
   versus `uphold_customer=True`?
3. **`refund_clawback`**: How does `refund(acct_id, grant_id, percent)` calculate the
   refund amount when part of the grant has already been consumed or is under a dispute
   hold, and can a refund go negative or spill onto other grants?
4. **`rollover_cap`**: Which grant types does `rollover_cap` constrain, and what happens
   when a new grant would push the account over `rollover_cap`?
5. **`expiry_boundary`**: Is a grant with `expires_on == on_date` still valid on `on_date`,
   or is it already expired?

## Using `ask_expert.py`

```bash
# 1. List open ambiguity topics (FREE — does not consume budget)
python ask_expert.py topics

# 2. Evaluate a concrete example scenario against the domain expert (costs 1 of 5 queries; max 12 ops)
python ask_expert.py check '[{"op":"add_account","args":["a1",500]},{"op":"grant_credits","args":["a1","g1",300,"2026-03-01","promo"]},{"op":"balance","args":["a1","2026-03-01"]}]'
```

Note: `topics` is free (0 queries). Each `check` call consumes 1 of your **5 allowed
queries** (1–12 operations per call). Dates in `check` JSON are ISO strings (`"YYYY-MM-DD"`).
