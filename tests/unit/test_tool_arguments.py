"""Strict model-argument validation: unknown/foreign values refuse without a guess (P2-2)."""

from __future__ import annotations

import pytest

from src.copilot.tool_arguments import ArgumentRefusal, ValidatedArguments, validate_model_arguments
from src.copilot.routing import understand
from src.copilot.tools.base import ToolContext
from src.copilot.tools.registry import ToolRegistry


@pytest.fixture()
def scoped_tctx(chat_app_factory):
    client = chat_app_factory()
    agent = client.app.state.collections_agent
    ctx = agent._retriever.retrieve("cus_iufrdrca", "What do they owe?")
    return client, ToolContext(ctx=ctx, altpay=agent._engine, frame=understand("What do they owe?"))


def _foreign_invoice(client) -> str:
    store = client.app.state.receivables_repository
    return next(i["invoice_id"] for i in store.get_customer_invoices("cus_39d8g8ea") if int(i["outstanding_cents"]) > 0)


def _foreign_contact(client) -> str:
    store = client.app.state.receivables_repository
    return store.get_customer_contacts("cus_39d8g8ea")[0]["contact_id"]


@pytest.mark.parametrize(
    "tool,args,reason",
    [
        ("send_payment_link_reminder", {"invoice_ids": ["inv_doesnotexist"], "channel": "email"}, "unknown_invoice"),
        ("propose_payment_plan", {"invoice_ids": ["inv_doesnotexist"], "num_instalments": 3}, "unknown_invoice"),
        (
            "schedule_message",
            {"channel": "email", "invoice_id": "inv_doesnotexist", "send_at_utc": "2031-04-01T15:00:00Z"},
            "unknown_invoice",
        ),
        ("offer_autopay", {"contact_id": "con_doesnotexist"}, "unknown_contact"),
        ("place_outbound_call", {"contact_id": "con_doesnotexist"}, "unknown_contact"),
        ("propose_payment_plan", {"invoice_ids": ["inv_2kn84akbaa"], "num_instalments": "many"}, "bad_instalments"),
        ("propose_payment_plan", {"invoice_ids": ["inv_2kn84akbaa"], "num_instalments": 9}, "bad_instalments"),
        ("propose_payment_plan", {"invoice_ids": ["inv_2kn84akbaa"], "num_instalments": 2.5}, "bad_instalments"),
        ("schedule_message", {"channel": "email", "send_at_utc": "2031-01-01T10:00:00Z"}, "past_date"),
        ("schedule_message", {"channel": "email", "send_at_utc": "not-a-date"}, "bad_date"),
        ("set_reminder_schedule", {"schedule": "sometimes"}, "bad_schedule"),
        ("send_payment_link_reminder", {"invoice_ids": ["inv_2kn84akbaa"], "channel": "carrier-pigeon"}, "bad_channel"),
        ("offer_autopay", {"customer_id": "cus_39d8g8ea"}, "tenant_override"),
        ("offer_autopay", {"weird": 1}, "unknown_argument"),
        ("get_gold_customer_balance_and_invoices", {"customer_id": "cus_39d8g8ea"}, "tenant_override"),
        ("get_gold_bank_settlements", {"limit": 3}, "unknown_argument"),
    ],
)
def test_invalid_arguments_refuse(scoped_tctx, tool, args, reason) -> None:
    client, tctx = scoped_tctx
    before = client.get("/altpay/budget").json()["spent_cents"]
    result = validate_model_arguments(tctx, tool, dict(args))
    assert isinstance(result, ArgumentRefusal)
    assert result.reason == reason
    assert result.message
    assert not result
    assert client.get("/altpay/budget").json()["spent_cents"] == before
    assert client.get("/api/customers/cus_iufrdrca").json()["oltp"]["payment_links"] == []


def test_foreign_invoice_and_contact_refuse(scoped_tctx) -> None:
    client, tctx = scoped_tctx
    foreign_inv = _foreign_invoice(client)
    foreign_contact = _foreign_contact(client)
    inv_result = validate_model_arguments(
        tctx, "send_payment_link_reminder", {"invoice_ids": [foreign_inv], "channel": "email"}
    )
    contact_result = validate_model_arguments(tctx, "offer_autopay", {"contact_id": foreign_contact})
    assert inv_result.reason == "unknown_invoice"
    assert contact_result.reason == "unknown_contact"
    assert "cus_39d8g8ea" not in inv_result.message
    assert "cus_39d8g8ea" not in contact_result.message


def test_valid_arguments_are_normalised_without_a_guess(scoped_tctx) -> None:
    _client, tctx = scoped_tctx
    result = validate_model_arguments(
        tctx,
        "propose_payment_plan",
        {"invoice_ids": ["QL-01702"], "num_instalments": "3"},
    )
    assert isinstance(result, ValidatedArguments)
    assert result.values["num_instalments"] == 3
    assert [inv["invoice_id"] for inv in result.values["target_invoices"]] == ["inv_2kn84akbaa"]


def test_registry_uses_the_shared_validator_for_model_calls(scoped_tctx) -> None:
    client, tctx = scoped_tctx
    before = client.get("/altpay/budget").json()["spent_cents"]
    answer, pending = ToolRegistry().stage_llm_tool_call(
        tctx,
        "send_payment_link_reminder",
        {"invoice_ids": ["inv_doesnotexist"], "channel": "email"},
    )
    assert pending is None
    assert "can't do that" in answer
    assert client.get("/altpay/budget").json()["spent_cents"] == before
