"""ATR-002: the weekly budget resets on the Monday boundary and never carries over.

The budget is `$500.00` Monday 00:00 UTC → Sunday 23:59:59 UTC. Spending some of it, advancing the
virtual clock past Sunday 23:59:59, and reading the budget again must show a full `$500.00` for the
new week while last week's append-only `budget_ledger` rows stay intact.
"""

from __future__ import annotations

from datetime import datetime, timedelta


def test_budget_week_rollover_resets_and_keeps_last_weeks_ledger(altpay_engine_factory) -> None:
    client, engine = altpay_engine_factory()

    # The virtual clock starts on the export's as-of Monday at 14:00 UTC.
    clock = client.get("/altpay/clock").json()
    start = datetime.fromisoformat(clock["current_utc"].replace("Z", "+00:00"))
    week_start = clock["week_start"]
    assert start.strftime("%Y-%m-%d") == week_start  # sanity: the week opens on a Monday

    # Spend one 15 s block of model time ($0.50) this week.
    spent = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 15.0}).json()
    assert spent["budget"]["spent_cents"] == 50
    assert spent["budget"]["remaining_cents"] == 49950

    # Advance past Sunday 23:59:59, into the next Monday at 00:00:00 UTC.
    days_to_next_monday = 7 - start.weekday()
    next_monday = (start + timedelta(days=days_to_next_monday)).replace(hour=0, minute=0, second=0, microsecond=0)
    assert next_monday > start.replace(hour=23, minute=59, second=59)  # the jump crosses the boundary
    client.post("/altpay/clock", json={"current_utc": next_monday.strftime("%Y-%m-%dT%H:%M:%SZ")})

    budget = client.get("/altpay/budget").json()
    assert budget["week_start"] == next_monday.strftime("%Y-%m-%d")
    assert budget["spent_cents"] == 0
    assert budget["remaining_cents"] == 50000  # full reset, no carry-over

    # Last week's ledger row is still there, untouched (append-only).
    with engine.db.read_connection() as conn:
        rows = conn.execute(
            "SELECT week_start, mechanism, cost_cents FROM budget_ledger ORDER BY created_at_utc"
        ).fetchall()
    assert [(r["week_start"], r["mechanism"], r["cost_cents"]) for r in rows] == [(week_start, "altpay_model", 50)]
