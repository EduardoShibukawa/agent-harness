"""Regression: settlement windows stay anchored to the Gold as-of date, not the virtual clock.

Gold is a snapshot as of `meta.json`'s as_of date (2031-03-31 here). Balances, aging and the answer's
"as of" note all report that date, so the settlement window must not shift when someone advances the
virtual clock — otherwise payments on the window boundary silently disappear from the reported totals
while the same answer still claims it is as-of the earlier date.
"""

from __future__ import annotations

from typing import Any, Callable

# Paid USD 598,426 cents on 2031-03-02 — the first day of the 30-day window. Advancing the clock one
# day used to move the start to 2031-03-03 and drop this payment from every settlement total.
BOUNDARY_CUSTOMER = "cus_zgc77g8e"
MESSAGE = "How much of what they paid last month has reached our bank?"


def _settlement_turn(client: Any, conversation_id: str) -> dict[str, Any]:
    res = client.post(
        "/chat",
        headers={"X-Customer-Id": BOUNDARY_CUSTOMER},
        json={"message": MESSAGE, "conversation_id": conversation_id},
    )
    assert res.status_code == 200
    return res.json()


def test_settlement_window_does_not_follow_the_virtual_clock(chat_app_factory: Callable[..., Any]) -> None:
    client = chat_app_factory()

    before = _settlement_turn(client, "window_before")
    assert "`2031-03-02` to `2031-03-31`" in before["answer"]
    assert "$15,220.32" in before["answer"]

    assert client.post("/altpay/clock", json={"advance_days": 1}).status_code == 200

    after = _settlement_turn(client, "window_after")
    assert "`2031-03-02` to `2031-03-31`" in after["answer"]
    assert "$15,220.32" in after["answer"]
    # The shifted window that used to appear after the clock moved.
    assert "`2031-03-03` to `2031-04-01`" not in after["answer"]

    before_chart = next(c for c in before["charts"] if c["id"] == "paid_vs_settled")
    after_chart = next(c for c in after["charts"] if c["id"] == "paid_vs_settled")
    assert before_chart["gross_cents"] == 1_522_032
    assert after_chart["gross_cents"] == before_chart["gross_cents"]
    assert after_chart["net_cents"] == before_chart["net_cents"]
    assert after_chart == before_chart
