"""Acceptance tests for ATR-002 (ATR-A01 through ATR-A07) — Fake AltPay API & Weekly Budget Gates."""

from __future__ import annotations

from pathlib import Path

from fastapi import FastAPI
from fastapi.testclient import TestClient

from tests.conftest import link_shared_gold
from altpay.client import AltPayClient, parse_utc_iso
from altpay.engine import AltPayEngine
from altpay.router import create_altpay_router
from src.config import BASE_DIR, Settings
from src.receivables.repository import ReceivablesRepository


def _make_altpay_client(tmp_path: Path) -> tuple[TestClient, AltPayEngine]:
    cfg = Settings(
        port=8000,
        llm_mode="deterministic",
        llm_base_url="https://api.openai.com/v1",
        llm_api_key="",
        llm_model="gpt-4o-mini",
        rate_limit_rpm=120,
        data_dir=BASE_DIR / "data",
        storage_dir=tmp_path / "storage",
    )
    link_shared_gold(cfg.storage_dir)
    store = ReceivablesRepository(cfg)
    store.ensure_loaded()
    engine = AltPayEngine(app_settings=cfg, store=store)
    engine.initialize(force_reset=True)

    app = FastAPI()
    app.state.altpay_engine = engine
    app.include_router(create_altpay_router())
    return TestClient(app), engine


def test_atr_a01_email_and_bounce_billing(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # Valid email -> delivered, debits 1 cent
    r1 = client.post(
        "/altpay/emails",
        json={
            "customer_id": "cus_iufrdrca",
            "contact_id": "con_iufrdrca",
            "subject": "Reminder",
            "body": "Please review invoice QL-01702.",
        },
    )
    assert r1.status_code == 200
    assert r1.json()["touch"]["status"] == "delivered"
    assert r1.json()["touch"]["cost_cents"] == 1
    assert r1.json()["budget"]["spent_cents"] == 1

    # Bounced email -> bounced, STILL debits 1 cent
    r2 = client.post(
        "/altpay/emails",
        json={
            "customer_id": "cus_iufrdrca",
            "contact_id": "con_39d8g8ea",
            "subject": "Reminder",
            "body": "Please review invoice QL-01702.",
        },
    )
    assert r2.status_code == 200
    assert r2.json()["touch"]["status"] == "bounced"
    assert r2.json()["touch"]["cost_cents"] == 1
    assert r2.json()["budget"]["spent_cents"] == 2


def test_atr_a02_sms_consent_and_local_window(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # 1. No SMS consent -> 422, 0 cost
    r_no_consent = client.post(
        "/altpay/sms",
        json={
            "customer_id": "cus_iufrdrca",
            "contact_id": "con_iufrdrca",
            "body": "Hi",
        },
    )
    assert r_no_consent.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    # 2. Has SMS consent, America/Los_Angeles at 14:00 UTC = 07:00 PDT (< 08:00) -> 422, 0 cost
    r_closed = client.post(
        "/altpay/sms",
        json={
            "customer_id": "cus_3whytrsn",
            "contact_id": "con_drahbtyw",
            "body": "Checking in",
        },
    )
    assert r_closed.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    # Schedule SMS for 08:05 PDT (15:05 UTC), then advance clock +2h to 16:00 UTC (09:00 PDT)
    r_sched = client.post(
        "/altpay/scheduled-messages",
        json={
            "customer_id": "cus_3whytrsn",
            "contact_id": "con_drahbtyw",
            "channel": "sms",
            "body": "Scheduled reminder",
            "send_at_utc": "2031-03-31T15:05:00Z",
        },
    )
    assert r_sched.status_code == 200
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    r_clk = client.post("/altpay/clock", json={"advance_hours": 2})
    assert r_clk.status_code == 200
    dispatched = r_clk.json()["dispatched_scheduled_messages"]
    assert len(dispatched) == 1
    assert dispatched[0]["status"] == "sent"
    assert client.get("/altpay/budget").json()["spent_cents"] == 5

    # Direct SMS at 16:00 UTC (09:00 PDT) now succeeds and debits another 5 cents
    r_open = client.post(
        "/altpay/sms",
        json={
            "customer_id": "cus_3whytrsn",
            "contact_id": "con_drahbtyw",
            "body": "Direct SMS now open",
        },
    )
    assert r_open.status_code == 200
    assert r_open.json()["touch"]["cost_cents"] == 5
    assert client.get("/altpay/budget").json()["spent_cents"] == 10


def test_atr_a03_outbound_call_rules(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # 1. Missing phone number -> 422, 0 cost
    r_nophone = client.post(
        "/altpay/calls",
        json={"customer_id": "cus_mimds96p", "contact_id": "con_uurynfdz"},
    )
    assert r_nophone.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    # 2. America/Denver at 14:00 UTC = 08:00 MDT (< 09:00) -> 422, 0 cost
    r_early = client.post(
        "/altpay/calls",
        json={"customer_id": "cus_4yy4sc8d", "contact_id": "con_j4fk6ykg"},
    )
    assert r_early.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 0

    # 3. Advance +2h -> 16:00 UTC = 10:00 MDT -> succeeds and debits 200 cents ($2.00)
    client.post("/altpay/clock", json={"advance_hours": 2})
    r_ok = client.post(
        "/altpay/calls",
        json={"customer_id": "cus_4yy4sc8d", "contact_id": "con_j4fk6ykg"},
    )
    assert r_ok.status_code == 200
    assert r_ok.json()["touch"]["cost_cents"] == 200
    assert r_ok.json()["budget"]["spent_cents"] == 200

    # 4. Saturday -> 422, 0 extra cost
    client.post("/altpay/clock", json={"current_utc": "2031-04-05T16:00:00Z"})  # Saturday
    r_sat = client.post(
        "/altpay/calls",
        json={"customer_id": "cus_4yy4sc8d", "contact_id": "con_j4fk6ykg"},
    )
    assert r_sat.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 200


def test_atr_a04_payment_link_exact_cents_and_currency(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # Off by 1 cent -> 422
    r_bad = client.post(
        "/altpay/payment-links",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa"],
            "amount_cents": 189380,
        },
    )
    assert r_bad.status_code == 422

    # Paid or void invoice -> 422
    r_void = client.post(
        "/altpay/payment-links",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_yrrawcfbaa"],  # already paid
            "amount_cents": 152931,
        },
    )
    assert r_void.status_code == 422

    # Exact total across 2 open USD invoices -> 200, free
    r_ok = client.post(
        "/altpay/payment-links",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa", "inv_pixprxctea"],
            "amount_cents": 189381 + 127840,
        },
    )
    assert r_ok.status_code == 200
    assert r_ok.json()["cost_cents"] == 0
    assert r_ok.json()["amount_cents"] == 317221


def test_atr_a05_payment_plan_validation(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # Only 1 instalment -> 422
    assert (
        client.post(
            "/altpay/payment-plans",
            json={
                "customer_id": "cus_iufrdrca",
                "invoice_ids": ["inv_2kn84akbaa"],
                "instalments": [{"due_date": "2031-04-01", "amount_cents": 189381}],
            },
        ).status_code
        == 422
    )

    # Instalment < 20000 cents -> 422
    assert (
        client.post(
            "/altpay/payment-plans",
            json={
                "customer_id": "cus_iufrdrca",
                "invoice_ids": ["inv_2kn84akbaa"],
                "instalments": [
                    {"due_date": "2031-04-01", "amount_cents": 15000},
                    {"due_date": "2031-04-15", "amount_cents": 174381},
                ],
            },
        ).status_code
        == 422
    )

    # Non-ascending dates -> 422
    assert (
        client.post(
            "/altpay/payment-plans",
            json={
                "customer_id": "cus_iufrdrca",
                "invoice_ids": ["inv_2kn84akbaa"],
                "instalments": [
                    {"due_date": "2031-04-15", "amount_cents": 100000},
                    {"due_date": "2031-04-10", "amount_cents": 89381},
                ],
            },
        ).status_code
        == 422
    )

    # Valid 3-instalment plan -> 200
    r_ok = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa"],
            "instalments": [
                {"due_date": "2031-03-31", "amount_cents": 63127},
                {"due_date": "2031-04-15", "amount_cents": 63127},
                {"due_date": "2031-04-30", "amount_cents": 63127},
            ],
        },
    )
    assert r_ok.status_code == 200
    assert r_ok.json()["total_amount_cents"] == 189381
    assert r_ok.json()["status"] == "offered"


def test_atr_a06_model_billing_rounding(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    r1 = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 1.2})
    assert r1.status_code == 200
    assert r1.json()["cost_cents"] == 50

    r2 = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 15.0})
    assert r2.status_code == 200
    assert r2.json()["cost_cents"] == 50

    r3 = client.post("/altpay/budget/model-usage", json={"elapsed_seconds": 15.1})
    assert r3.status_code == 200
    assert r3.json()["cost_cents"] == 100

    assert client.get("/altpay/budget").json()["spent_cents"] == 200


def test_atr_a07_idempotency_complaints_and_churn(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    # Idempotency replay does not double-charge or double-touch
    for _ in range(3):
        r = client.post(
            "/altpay/emails",
            json={
                "customer_id": "cus_iufrdrca",
                "contact_id": "con_iufrdrca",
                "body": "Touch 1",
                "idempotency_key": "idem-touch-1",
            },
        )
        assert r.status_code == 200
    assert client.get("/altpay/budget").json()["spent_cents"] == 1

    # Touch 2 (within <= 2/week limit) -> no complaint
    r2 = client.post(
        "/altpay/emails",
        json={"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Touch 2"},
    )
    assert r2.status_code == 200
    assert r2.json()["touch"]["outcome"] != "complaint"
    assert r2.json()["customer_state"]["complaints_count"] == 0

    # Touch 3 (> 2 manual touches in same week) without confirming the complaint -> 409, nothing sent (ARCH-24)
    touch3 = {"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Touch 3"}
    refused = client.post("/altpay/emails", json=touch3)
    assert refused.status_code == 409 and "cause a complaint" in refused.json()["detail"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 2

    # Touch 3 confirmed -> 1st complaint, opts out SMS
    r3 = client.post("/altpay/emails", json={**touch3, "confirm_fatigue": "complaint"})
    assert r3.status_code == 200
    assert r3.json()["touch"]["outcome"] == "complaint"
    assert r3.json()["customer_state"]["complaints_count"] == 1
    assert r3.json()["customer_state"]["opted_out_sms"] == 1
    assert r3.json()["customer_state"]["churned"] == 0

    # Touch 4 -> 2nd complaint, customer permanently churns
    touch4 = {"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Touch 4"}
    assert client.post("/altpay/emails", json={**touch4, "confirm_fatigue": "complaint"}).status_code == 409
    r4 = client.post("/altpay/emails", json={**touch4, "confirm_fatigue": "churn"})
    assert r4.status_code == 200
    assert r4.json()["touch"]["outcome"] == "complaint"
    assert r4.json()["customer_state"]["complaints_count"] == 2
    assert r4.json()["customer_state"]["churned"] == 1

    # Touch 5 -> blocked with 422 because customer churned
    r5 = client.post(
        "/altpay/emails",
        json={"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Touch 5"},
    )
    assert r5.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 4

    # Reminder schedule and autopay offer endpoints work cleanly
    r_rem = client.put("/altpay/reminders/cus_3whytrsn", json={"schedule": "firm"})
    assert r_rem.status_code == 200
    assert r_rem.json()["reminder_schedule"] == "firm"

    r_auto = client.post(
        "/altpay/autopay-offers",
        json={"customer_id": "cus_3whytrsn", "contact_id": "con_drahbtyw"},
    )
    assert r_auto.status_code == 200
    assert r_auto.json()["applies_only_to_future_invoices"] is True


def test_altpay_tool_manifest_and_client_transports(tmp_path: Path) -> None:
    http_client, engine = _make_altpay_client(tmp_path)

    # 1. HTTP tool-manifest discovery & invocation endpoints
    r_tools = http_client.get("/altpay/tools")
    assert r_tools.status_code == 200
    tool_names = {t["name"] for t in r_tools.json()["tools"]}
    assert {
        "altpay_get_budget",
        "altpay_get_clock",
        "altpay_send_email",
        "altpay_create_payment_link",
        "altpay_create_payment_plan",
        "altpay_offer_autopay",
        "altpay_set_reminder_schedule",
        "altpay_get_customer_snapshot",
    }.issubset(tool_names)

    r_unknown = http_client.post("/altpay/tools/call", json={"name": "altpay_nonexistent", "arguments": {}})
    assert r_unknown.status_code == 404

    r_link = http_client.post(
        "/altpay/tools/call",
        json={
            "name": "altpay_create_payment_link",
            "arguments": {
                "customer_id": "cus_iufrdrca",
                "invoice_ids": ["inv_2kn84akbaa"],
                "amount_cents": 189381,
            },
        },
    )
    assert r_link.status_code == 200
    link_id = r_link.json()["result"]["link_id"]
    assert link_id.startswith("lnk_")

    # 2. AltPayClient over HTTP using tool calls
    tools_http_sdk = AltPayClient(http_client=http_client, use_tool_calls=True)
    assert len(tools_http_sdk.list_tools()) == len(tool_names)
    email_res = tools_http_sdk.send_email(
        customer_id="cus_iufrdrca",
        contact_id="con_iufrdrca",
        body="Tool-call HTTP email test",
        invoice_ids=["inv_2kn84akbaa"],
        payment_link_id=link_id,
    )
    assert email_res["touch"]["status"] == "delivered"
    assert email_res["touch"]["cost_cents"] == 1
    assert tools_http_sdk.get_budget()["spent_cents"] == 1

    # 3. AltPayClient in-process using tool calls
    tools_local_sdk = AltPayClient(engine=engine, use_tool_calls=True)
    snap = tools_local_sdk.get_customer_oltp_snapshot("cus_iufrdrca")
    assert snap["budget"]["spent_cents"] == 1
    assert len(snap["payment_links"]) == 1


def _brindlecove_reminders(res: dict) -> list[tuple[str, str]]:
    return sorted(
        (t["occurred_at_utc"][:10], t["invoice_id"])
        for t in res["dispatched_reminders"]
        if t["customer_id"] == "cus_iufrdrca"
    )


def test_builtin_reminders_fire_on_clock_advance_per_schedule(tmp_path: Path) -> None:
    """CON-002: built-in reminders follow the customer's schedule as virtual time moves."""
    client, engine = _make_altpay_client(tmp_path)

    # Brindlecove invoices: QL-01702 due 03-22, QL-01867 due 03-27, QL-01878 due 04-04.
    # standard over (03-31 14:00, 04-02 14:00]: only QL-01878's "3 days before" on 04-01.
    res = client.post("/altpay/clock", json={"advance_days": 2}).json()
    assert _brindlecove_reminders(res) == [("2031-04-01", "inv_j2kp8rnbaa")]
    reminder = next(t for t in res["dispatched_reminders"] if t["customer_id"] == "cus_iufrdrca")
    assert reminder["mechanism"] == "invoice_reminder"
    assert reminder["contact_id"] == "con_iufrdrca"  # primary contact
    assert reminder["cost_cents"] == 0

    # Free, and outside the manual-touch fatigue limit
    assert client.get("/altpay/budget").json()["spent_cents"] == 0
    snap = client.get("/altpay/customers/cus_iufrdrca/snapshot").json()
    assert snap["runtime_state"]["complaints_count"] == 0
    assert snap["manual_touches_this_week"] == 0

    # The clock cannot be rewound to replay the same window (review #2), and reminders stay
    # idempotent per invoice and day at the engine level as well.
    assert client.post("/altpay/clock", json={"current_utc": "2031-03-31T14:00:00Z"}).status_code == 422
    with engine.db.immediate_transaction() as conn:
        replay = engine._send_builtin_reminders_in_tx(
            conn,
            parse_utc_iso("2031-03-31T14:00:00Z"),
            parse_utc_iso("2031-04-02T14:00:00Z"),
        )
    assert [t for t in replay if t["customer_id"] == "cus_iufrdrca"] == []


def test_builtin_reminder_schedules_firm_and_off(tmp_path: Path) -> None:
    client, _ = _make_altpay_client(tmp_path)

    assert client.put("/altpay/reminders/cus_iufrdrca", json={"schedule": "firm"}).status_code == 200
    res = client.post("/altpay/clock", json={"advance_days": 2}).json()
    # firm: QL-01702 at +9 days on 03-31 (every 3 days while overdue) and QL-01878 at -3 on 04-01
    assert _brindlecove_reminders(res) == [
        ("2031-03-31", "inv_2kn84akbaa"),
        ("2031-04-01", "inv_j2kp8rnbaa"),
    ]

    assert client.put("/altpay/reminders/cus_iufrdrca", json={"schedule": "off"}).status_code == 200
    res_off = client.post("/altpay/clock", json={"advance_days": 7}).json()
    assert _brindlecove_reminders(res_off) == []


# ---------------------------------------------------------------------------
# Review findings #2, #3, #4, #23
# ---------------------------------------------------------------------------
def test_review_02_clock_never_moves_backwards(altpay_engine_factory) -> None:
    client, engine = altpay_engine_factory()
    engine.record_model_usage(elapsed_seconds=15000)  # 1000 blocks x 50c = the whole $500 week
    assert client.get("/altpay/budget").json()["remaining_cents"] == 0

    r_back = client.post("/altpay/clock", json={"current_utc": "2031-03-20T14:00:00Z"})
    assert r_back.status_code == 422
    assert client.post("/altpay/clock", json={"advance_days": -14}).status_code == 422
    assert client.post("/altpay/clock", json={"advance_hours": -1}).status_code == 422
    assert client.get("/altpay/clock").json()["current_utc"] == "2031-03-31T14:00:00Z"
    assert client.get("/altpay/budget").json()["remaining_cents"] == 0
    # Forward (and a no-op "same instant") still work.
    assert client.post("/altpay/clock", json={"current_utc": "2031-03-31T14:00:00Z"}).status_code == 200
    assert client.post("/altpay/clock", json={"advance_hours": 1}).status_code == 200


def test_review_03_duplicate_invoice_ids_rejected(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    dup = ["inv_2kn84akbaa", " INV_2KN84AKBAA "]
    r_link = client.post(
        "/altpay/payment-links", json={"customer_id": "cus_iufrdrca", "invoice_ids": dup, "amount_cents": 2 * 189381}
    )
    assert r_link.status_code == 422 and "Duplicate" in r_link.json()["detail"]
    r_plan = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": dup,
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 189381},
                {"due_date": "2031-04-30", "amount_cents": 189381},
            ],
        },
    )
    assert r_plan.status_code == 422 and "Duplicate" in r_plan.json()["detail"]
    r_call = client.post(
        "/altpay/calls", json={"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "invoice_ids": dup}
    )
    assert r_call.status_code == 422 and "Duplicate" in r_call.json()["detail"]
    assert client.get("/altpay/budget").json()["spent_cents"] == 0
    snap = client.get("/altpay/customers/cus_iufrdrca/snapshot").json()
    assert snap["payment_links"] == [] and snap["payment_plans"] == [] and snap["runtime_paid_by_invoice"] == {}


def test_review_04_churned_customer_blocks_link_plan_and_schedule(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    for i, confirm in enumerate(("none", "none", "complaint", "churn")):  # touches 3 and 4 -> 2 complaints -> churn
        client.post(
            "/altpay/emails",
            json={
                "customer_id": "cus_iufrdrca",
                "contact_id": "con_iufrdrca",
                "body": f"t{i}",
                "confirm_fatigue": confirm,
            },
        )
    assert client.get("/altpay/customers/cus_iufrdrca/snapshot").json()["runtime_state"]["churned"] == 1

    r_link = client.post(
        "/altpay/payment-links",
        json={"customer_id": "cus_iufrdrca", "invoice_ids": ["inv_2kn84akbaa"], "amount_cents": 189381},
    )
    r_plan = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa"],
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 94690},
                {"due_date": "2031-04-30", "amount_cents": 94691},
            ],
        },
    )
    r_sched = client.put("/altpay/reminders/cus_iufrdrca", json={"schedule": "firm"})
    for r in (r_link, r_plan, r_sched):
        assert r.status_code == 422
        assert "churned" in r.json()["detail"]


def test_review_23_plan_date_order_message_reads_correctly(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    r = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa"],
            "instalments": [
                {"due_date": "2031-04-30", "amount_cents": 94690},
                {"due_date": "2031-04-15", "amount_cents": 94691},
            ],
        },
    )
    assert r.status_code == 422
    assert "2031-04-30 must be before 2031-04-15" in r.json()["detail"]


def test_review_12_plan_and_autopay_answered_only_after_delivery(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    plan = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": "cus_iufrdrca",
            "invoice_ids": ["inv_2kn84akbaa"],
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 94690},
                {"due_date": "2031-04-30", "amount_cents": 94691},
            ],
        },
    ).json()
    assert plan["status"] == "offered"
    offer = client.post(
        "/altpay/autopay-offers", json={"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca"}
    ).json()
    assert offer["status"] == "offered"
    snap = client.get("/altpay/customers/cus_iufrdrca/snapshot").json()
    assert snap["runtime_state"]["autopay_enrolled"] == 0
    # Delivering both ids in a delivered email lets the customer respond (or leave them offered if ignored).
    sent = client.post(
        "/altpay/emails",
        json={
            "customer_id": "cus_iufrdrca",
            "contact_id": "con_iufrdrca",
            "body": f"Plan {plan['plan_id']} and Auto-Pay {offer['offer_id']}",
        },
    ).json()
    assert {r["id"] for r in sent["offer_responses"]} == {plan["plan_id"], offer["offer_id"]}


def test_review_12_bounced_contact_never_accepts_autopay(altpay_engine_factory) -> None:
    client, engine = altpay_engine_factory()
    store = engine.store
    bounced = None
    for c in store.list_customers():
        bounced = next((x for x in store.get_customer_contacts(c["customer_id"]) if x.get("email_bounced_at")), None)
        if bounced:
            break
    assert bounced is not None
    cid = bounced["customer_id"]
    offer = client.post("/altpay/autopay-offers", json={"customer_id": cid, "contact_id": bounced["contact_id"]}).json()
    sent = client.post(
        "/altpay/emails",
        json={"customer_id": cid, "contact_id": bounced["contact_id"], "body": f"Offer {offer['offer_id']}"},
    ).json()
    assert sent["touch"]["status"] == "bounced" and sent["offer_responses"] == []
    snap = client.get(f"/altpay/customers/{cid}/snapshot").json()
    assert snap["autopay_offers"][0]["status"] == "offered"
    assert snap["runtime_state"]["autopay_enrolled"] == 0


# --- ARCH-08: idempotency keys are scoped to (customer, mechanism) --------------------------------
def test_idempotency_key_is_scoped_per_customer_and_mechanism(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    spent = lambda: client.get("/altpay/budget").json()["spent_cents"]  # noqa: E731
    a = {"customer_id": "cus_iufrdrca", "contact_id": "con_iufrdrca", "body": "Hi", "idempotency_key": "k-shared"}
    b = {"customer_id": "cus_3whytrsn", "contact_id": "con_drahbtyw", "body": "Hi", "idempotency_key": "k-shared"}

    first = client.post("/altpay/emails", json=a).json()
    other_customer = client.post("/altpay/emails", json=b).json()
    assert other_customer["idempotent_replay"] is False
    assert other_customer["touch"]["customer_id"] == "cus_3whytrsn"
    assert other_customer["touch"]["touch_id"] != first["touch"]["touch_id"]
    assert spent() == 2  # both emails billed

    client.post("/altpay/clock", json={"advance_hours": 2})  # 09:00 in Los Angeles: SMS window open
    sms = client.post("/altpay/sms", json=b).json()
    assert sms["idempotent_replay"] is False and sms["touch"]["mechanism"] == "sms"
    assert spent() == 7

    replay = client.post("/altpay/emails", json=b).json()
    assert replay["idempotent_replay"] is True and replay["touch"]["touch_id"] == other_customer["touch"]["touch_id"]
    assert "request_hash" not in replay["touch"]
    conflict = client.post("/altpay/emails", json={**b, "body": "Something else"})
    assert conflict.status_code == 409
    assert spent() == 7
