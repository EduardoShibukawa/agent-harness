"""Wave 4.2C oracle: the read-only unit-economics ops endpoint (``GET /api/ops/summary``).

Every monetary figure is integer cents, computed only from existing ledgers/gold. These tests
check the response contract, the documented formulas, read-only behaviour, and that real spend
flows through to the snapshot. They drive the in-process copilot + AltPay app via the shared
``chat_app_factory`` fixture, so no server, network, or model key is needed.
"""

from __future__ import annotations

# Fields that must always be integers (monetary values in cents, counts, or basis points).
_INT_FIELDS = (
    "days_elapsed",
    "days_in_week",
    "spent_cents",
    "week_run_rate_cents",
    "projected_spend_cents",
    "weekly_limit_cents",
    "collected_cents",
    "cost_per_dollar_collected_cents",
    "model_cost_cents",
    "assistant_turns",
    "model_cost_per_turn_cents",
    "deterministic_turns",
    "llm_turns",
    "total_turns",
    "approvals_issued",
    "approvals_consumed",
    "approvals_rejected",
    "approval_rate_bps",
    "customers_at_two_touches",
)

_REQUIRED_FIELDS = _INT_FIELDS + (
    "week_start",
    "current_utc",
    "spend_by_mechanism",
    "deterministic_turn_pct",
    "customer_ids_at_two_touches",
)


def test_ops_summary_contract_formulas_and_read_only(chat_app_factory) -> None:
    client = chat_app_factory()

    first = client.get("/api/ops/summary")
    assert first.status_code == 200, first.text
    body = first.json()

    for field in _REQUIRED_FIELDS:
        assert field in body, f"missing field: {field}"
    for field in _INT_FIELDS:
        assert isinstance(body[field], int), f"{field} must be an integer, got {body[field]!r}"
    assert isinstance(body["spend_by_mechanism"], dict)
    assert isinstance(body["customer_ids_at_two_touches"], list)

    # Documented formulas hold for whatever baseline state the fresh OLTP has.
    assert body["days_in_week"] == 7
    assert 1 <= body["days_elapsed"] <= 7
    assert body["week_run_rate_cents"] == round(body["spent_cents"] / body["days_elapsed"])
    assert body["projected_spend_cents"] == body["week_run_rate_cents"] * 7

    collected = body["collected_cents"]
    assert body["cost_per_dollar_collected_cents"] == (
        round(body["spent_cents"] * 100 / collected) if collected > 0 else 0
    )

    turns = body["assistant_turns"]
    assert body["model_cost_per_turn_cents"] == (round(body["model_cost_cents"] / turns) if turns else 0)
    assert body["total_turns"] == body["deterministic_turns"] + body["llm_turns"]

    decided = body["approvals_consumed"] + body["approvals_rejected"]
    assert body["approval_rate_bps"] == (round(10000 * body["approvals_consumed"] / decided) if decided else 0)

    assert body["customers_at_two_touches"] == len(body["customer_ids_at_two_touches"])

    # Read-only: a repeated read neither advances the clock nor changes any ledger figure.
    second = client.get("/api/ops/summary")
    assert second.status_code == 200
    assert second.json() == body


def test_ops_summary_reflects_real_spend(chat_app_factory) -> None:
    client = chat_app_factory()
    before = client.get("/api/ops/summary").json()

    # A single email costs $0.01 = 1 cent and is a valid AltPay write through the public UI route.
    sent = client.post(
        "/altpay/emails",
        json={"customer_id": "cus_fzwj5eqp", "contact_id": "con_z7aug9hy", "body": "Reminder"},
    )
    assert sent.status_code == 200, sent.text

    after = client.get("/api/ops/summary").json()
    assert after["spent_cents"] == before["spent_cents"] + 1
    email = after["spend_by_mechanism"].get("email") or {}
    assert (
        int(email.get("spent_cents", 0))
        == int((before["spend_by_mechanism"].get("email") or {}).get("spent_cents", 0)) + 1
    )
    assert after["week_run_rate_cents"] == round(after["spent_cents"] / after["days_elapsed"])
    assert after["projected_spend_cents"] == after["week_run_rate_cents"] * 7


def test_ops_summary_documents_every_metric_formula() -> None:
    """The endpoint's docstring is the contract: each required metric's formula is documented."""
    import inspect

    import pytest

    pytest.importorskip("altpay", reason="product package not vendored in this repo")
    from src.copilot.app import create_copilot_app

    # The endpoint is a nested function; read the factory's source to reach its docstring.
    source = inspect.getsource(create_copilot_app)
    start = source.index("def ops_summary")
    section = source[start:]
    for token in (
        "days_elapsed",
        "week_run_rate_cents",
        "projected_spend_cents",
        "spend_by_mechanism",
        "cost_per_dollar_collected_cents",
        "model_cost_per_turn_cents",
        "deterministic_turn_pct",
        "approval_rate_bps",
        "customers_at_two_touches",
    ):
        assert token in section, f"formula for {token} not documented on the endpoint"
