"""Tests for grounded /chat charts and upgraded UI compliance layout."""


def test_chat_returns_grounded_aging_and_settlement_charts(chat_app_factory) -> None:
    # Hermetic: a temp OLTP over the shared test gold, never the developer's .storage/.
    with chat_app_factory() as client:
        res = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={
                "message": "Show overdue aging breakdown and how much of last month payments reached our bank.",
                "conversation_id": "conv_charts_test",
            },
        )
        assert res.status_code == 200
        data = res.json()
        charts = data.get("charts")
        assert isinstance(charts, list)
        assert len(charts) == 2
        ids = {c["id"] for c in charts}
        assert ids == {"aging_breakdown", "paid_vs_settled"}
        aging = next(c for c in charts if c["id"] == "aging_breakdown")
        assert aging["total_cents"] >= 0
        assert len(aging["items"]) == 5


def test_combined_aging_and_six_month_settlement_query(chat_app_factory) -> None:
    # Hermetic: a temp OLTP over the shared test gold, never the developer's .storage/.
    with chat_app_factory() as client:
        res = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_j6ah47im"},
            json={
                "message": "Show overdue aging breakdown and how much of last six month payments reached our bank.",
                "conversation_id": "conv_6m_test",
            },
        )
        assert res.status_code == 200
        data = res.json()
        assert "get_gold_customer_balance_and_invoices" in data["gold_tools_used"]
        assert "get_gold_bank_settlements" in data["gold_tools_used"]
        assert "last 6 months" in data["answer"]
        assert len(data["charts"]) == 2
        assert "last 6 months" in data["charts"][1]["title"]


def test_ptbr_query_and_dynamic_clock_window(chat_app_factory) -> None:
    # Hermetic: a temp OLTP over the shared test gold, never the developer's .storage/.
    with chat_app_factory() as client:
        res = client.post(
            "/chat",
            headers={"X-Customer-Id": "cus_iufrdrca"},
            json={
                "message": "Mostre as faturas vencidas e quanto pagou nos últimos 6 meses que caiu no banco.",
                "conversation_id": "conv_ptbr_test",
            },
        )
        assert res.status_code == 200
        data = res.json()
        assert "get_gold_customer_balance_and_invoices" in data["gold_tools_used"]
        assert "get_gold_bank_settlements" in data["gold_tools_used"]
        # Portuguese question -> Portuguese answer (review #17); the chart still uses the 6-month window.
        assert "deve hoje" in data["answer"] and "No período" in data["answer"]
        assert "last 6 months" in data["charts"][1]["title"]
        assert len(data["charts"]) == 2


# ---------------------------------------------------------------------------
# Review finding #19: pending payouts are not fees.
# ---------------------------------------------------------------------------
def test_review_19_settlement_chart_splits_pending_from_fees(chat_app_factory) -> None:
    client = chat_app_factory()
    data = client.post(
        "/chat",
        headers={"X-Customer-Id": "cus_iufrdrca"},
        json={"message": "How much of what they paid last month has reached our bank?", "conversation_id": "c19"},
    ).json()
    chart = next(c for c in data["charts"] if c["type"] == "settlement_split")
    assert chart["gross_cents"] == 230411
    assert chart["net_cents"] == 149873
    assert chart["pending_cents"] == 77480
    assert chart["deductions_cents"] == 3058
    assert chart["efficiency_pct"] == 98.0


# ---------------------------------------------------------------------------
# Review finding #20: the clock does not move the Gold export's as-of date.
# ---------------------------------------------------------------------------
def test_review_20_aging_anchor_survives_clock_advance(chat_app_factory) -> None:
    client = chat_app_factory()
    client.post("/altpay/clock", json={"advance_days": 1})
    detail = client.get("/api/customers/cus_iufrdrca").json()
    assert detail["as_of_date"] == "2031-03-31"
    assert detail["clock"]["current_utc"].startswith("2031-04-01")


def test_chat_aging_chart_uses_the_official_buckets(chat_app_factory) -> None:
    """UX-06: 61-90 and 90+ are separate bars (CON-001), with the same totals as gold."""
    with chat_app_factory() as client:
        data = client.post(
            "/chat", headers={"X-Customer-Id": "cus_zxw8qdrc"}, json={"message": "Show the aging breakdown"}
        ).json()
    aging = next(c for c in data["charts"] if c["id"] == "aging_breakdown")
    values = {i["label"]: i["value_cents"] for i in aging["items"]}
    assert values == {
        "Current (not due)": 375466,
        "1-30 days overdue": 0,
        "31-60 days overdue": 0,
        "61-90 days overdue": 1039607,
        "90+ days overdue": 826048,
    }
