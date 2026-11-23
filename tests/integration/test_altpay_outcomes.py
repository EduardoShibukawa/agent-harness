"""Consolidated review, group 1: AltPay outcomes that move money (and those that do not)."""

from __future__ import annotations

import pytest

import altpay.simulator as simulator_mod
from altpay.simulator import SimulatedTouchResult

CID = "cus_iufrdrca"  # Brindlecove Dental
CONTACT = "con_iufrdrca"
INV = "inv_2kn84akbaa"  # 189381 cents open
INV_OPEN_CENTS = 189381


def _force_outcome(monkeypatch: pytest.MonkeyPatch, status: str, outcome: str, plan_answer: str = "accepted") -> None:
    monkeypatch.setattr(
        simulator_mod,
        "simulate_touch_outcome",
        lambda **_: SimulatedTouchResult(status, outcome, status not in {"bounced", "voicemail", "no_answer"}, False),
    )
    monkeypatch.setattr(simulator_mod, "simulate_plan_or_autopay_response", lambda **_: plan_answer)


def _link(client) -> dict:
    r = client.post(
        "/altpay/payment-links", json={"customer_id": CID, "invoice_ids": [INV], "amount_cents": INV_OPEN_CENTS}
    )
    assert r.status_code == 200, r.text
    return r.json()


def _plan(client) -> dict:
    r = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": CID,
            "invoice_ids": [INV],
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 94690},
                {"due_date": "2031-04-30", "amount_cents": 94691},
            ],
        },
    )
    assert r.status_code == 200, r.text
    return r.json()


def test_g1_01_email_paid_outcome_records_payment_marks_link_paid_and_balance_drops(
    chat_app_factory, monkeypatch
) -> None:
    client = chat_app_factory()
    before = client.post(
        "/chat",
        headers={"X-Customer-Id": CID},
        json={"message": "What do they owe right now?", "conversation_id": "g1"},
    )
    assert "3,779.06" in before.json()["answer"]

    link = _link(client)
    _force_outcome(monkeypatch, "delivered", "paid")
    sent = client.post(
        "/altpay/emails",
        json={
            "customer_id": CID,
            "contact_id": CONTACT,
            "body": f"Pay here {link['url']}",
            "payment_link_id": link["link_id"],
        },
    ).json()
    assert sent["touch"]["outcome"] == "paid"
    assert sent["runtime_payments"] == [
        {
            "runtime_payment_id": sent["runtime_payments"][0]["runtime_payment_id"],
            "invoice_id": INV,
            "amount_cents": INV_OPEN_CENTS,
        }
    ]
    snap = client.get(f"/altpay/customers/{CID}/snapshot").json()
    assert snap["runtime_paid_by_invoice"] == {INV: INV_OPEN_CENTS}
    assert snap["payment_links"][0]["status"] == "paid"

    after = client.post(
        "/chat",
        headers={"X-Customer-Id": CID},
        json={"message": "What do they owe right now?", "conversation_id": "g1"},
    )
    assert "1,885.25" in after.json()["answer"]  # 3,779.06 - 1,893.81

    # A paid link can never be paid twice by a later message: delivering it again is refused, uncharged.
    spent = client.get("/altpay/budget").json()["spent_cents"]
    again = client.post(
        "/altpay/emails",
        json={"customer_id": CID, "contact_id": CONTACT, "body": "again", "payment_link_id": link["link_id"]},
    )
    assert again.status_code == 422 and "is paid" in again.json()["detail"]
    assert client.get("/altpay/budget").json()["spent_cents"] == spent


# --- CORRECTNESS-02: a link is revalidated against the exact open balance when it is delivered ---
def test_link_with_an_outdated_amount_is_refused_and_superseded(altpay_engine_factory, monkeypatch) -> None:
    client, engine = altpay_engine_factory()
    both = ["inv_2kn84akbaa", "inv_pixprxctea"]  # QL-01702 + QL-01867, 317221 cents together
    r = client.post("/altpay/payment-links", json={"customer_id": CID, "invoice_ids": both, "amount_cents": 317221})
    assert r.status_code == 200, r.text
    link = r.json()
    with engine.db.immediate_transaction() as conn:  # QL-01702 is paid (e.g. on a call) after the link was made
        engine._record_runtime_payments_in_tx(
            conn, canon_cid=CID, invoice_ids=[INV], paid_at_utc="2031-03-31T14:00:00Z", source_touch_id="test"
        )
    for path, extra in (
        ("/altpay/emails", {}),
        ("/altpay/scheduled-messages", {"channel": "email", "send_at_utc": "2031-03-31T18:00:00Z"}),
    ):
        refused = client.post(
            path,
            json={
                "customer_id": CID,
                "contact_id": CONTACT,
                "body": "Pay",
                "payment_link_id": link["link_id"],
                **extra,
            },
        )
        assert refused.status_code == 422, refused.text
    assert client.get("/altpay/budget").json()["spent_cents"] == 0
    snap = client.get(f"/altpay/customers/{CID}/snapshot").json()
    assert snap["payment_links"][0]["status"] == "superseded"
    assert not snap["touch_events"] or all(t["is_historical"] for t in snap["touch_events"])


def test_g1_01_promise_to_pay_is_a_signal_only(altpay_engine_factory, monkeypatch) -> None:
    client, _ = altpay_engine_factory()
    link = _link(client)
    _force_outcome(monkeypatch, "delivered", "promise_to_pay")
    sent = client.post(
        "/altpay/emails",
        json={"customer_id": CID, "contact_id": CONTACT, "body": "x", "payment_link_id": link["link_id"]},
    ).json()
    assert sent["runtime_payments"] == []
    snap = client.get(f"/altpay/customers/{CID}/snapshot").json()
    assert snap["runtime_paid_by_invoice"] == {}
    assert snap["payment_links"][0]["status"] == "sent"


def test_g1_01_unknown_link_is_refused_without_charge(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    r = client.post(
        "/altpay/emails", json={"customer_id": CID, "contact_id": CONTACT, "body": "x", "payment_link_id": "lnk_nope"}
    )
    assert r.status_code == 422
    assert client.get("/altpay/budget").json()["spent_cents"] == 0


def test_g1_03_paid_on_call_never_accepts_a_plan_for_the_paid_invoice(altpay_engine_factory, monkeypatch) -> None:
    client, _ = altpay_engine_factory()
    plan = _plan(client)
    client.post("/altpay/clock", json={"advance_hours": 2})  # 10:00 in Denver: call window open
    _force_outcome(monkeypatch, "answered", "paid_on_call", plan_answer="accepted")
    call = client.post(
        "/altpay/calls",
        json={"customer_id": CID, "contact_id": CONTACT, "invoice_ids": [INV], "payment_plan_id": plan["plan_id"]},
    )
    assert call.status_code == 200, call.text
    body = call.json()
    assert [p["invoice_id"] for p in body["runtime_payments"]] == [INV]
    assert body["offer_responses"] == [{"kind": "payment_plan", "id": plan["plan_id"], "status": "cancelled"}]
    snap = client.get(f"/altpay/customers/{CID}/snapshot").json()
    assert snap["payment_plans"][0]["status"] == "cancelled"


def test_g1_03_one_live_plan_per_invoice(altpay_engine_factory, monkeypatch) -> None:
    client, _ = altpay_engine_factory()
    first = _plan(client)
    second = _plan(client)
    assert second["superseded_plan_ids"] == [first["plan_id"]]
    statuses = {
        p["plan_id"]: p["status"] for p in client.get(f"/altpay/customers/{CID}/snapshot").json()["payment_plans"]
    }
    assert statuses == {first["plan_id"]: "superseded", second["plan_id"]: "offered"}

    # Once a plan is accepted, a new plan for the same invoice is refused.
    _force_outcome(monkeypatch, "delivered", "replied", plan_answer="accepted")
    client.post("/altpay/emails", json={"customer_id": CID, "contact_id": CONTACT, "body": f"Plan {second['plan_id']}"})
    r = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": CID,
            "invoice_ids": [INV],
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 94690},
                {"due_date": "2031-04-30", "amount_cents": 94691},
            ],
        },
    )
    assert r.status_code == 422 and "accepted payment plan" in r.json()["detail"]


# --- CORRECTNESS-03: an accepted plan is completed only when every invoice it covers is paid ------
def test_accepted_plan_completes_only_when_all_invoices_are_paid(altpay_engine_factory, monkeypatch) -> None:
    client, engine = altpay_engine_factory()
    second = "inv_pixprxctea"  # QL-01867, 127840 cents
    plan = client.post(
        "/altpay/payment-plans",
        json={
            "customer_id": CID,
            "invoice_ids": [INV, second],
            "instalments": [
                {"due_date": "2031-04-15", "amount_cents": 158610},
                {"due_date": "2031-04-30", "amount_cents": 158611},
            ],
        },
    ).json()
    _force_outcome(monkeypatch, "delivered", "replied", plan_answer="accepted")
    client.post("/altpay/emails", json={"customer_id": CID, "contact_id": CONTACT, "body": f"Plan {plan['plan_id']}"})
    status = lambda: client.get(f"/altpay/customers/{CID}/snapshot").json()["payment_plans"][0]["status"]  # noqa: E731
    assert status() == "accepted"

    def pay(iid: str) -> None:
        with engine.db.immediate_transaction() as conn:
            engine._record_runtime_payments_in_tx(
                conn, canon_cid=CID, invoice_ids=[iid], paid_at_utc="2031-03-31T14:00:00Z", source_touch_id="test"
            )

    pay(INV)
    assert status() == "accepted"  # QL-01867 still owes 1,278.40
    pay(second)
    assert status() == "completed"


def test_clock_jump_replays_in_time_order_a_mid_jump_payment_stops_later_reminders(
    altpay_engine_factory, monkeypatch: pytest.MonkeyPatch
) -> None:
    """CORRECTNESS-04: a scheduled message whose link is paid mid-jump; reminders after it check the
    account at their own instant, so the paid invoice gets no reminder after the payment."""
    client, _engine = altpay_engine_factory()
    real = simulator_mod.simulate_touch_outcome

    def paid_through_link(**kwargs):
        if kwargs.get("has_payment_link"):
            return SimulatedTouchResult("delivered", "paid", True, False)
        return real(**kwargs)

    monkeypatch.setattr(simulator_mod, "simulate_touch_outcome", paid_through_link)
    assert client.put(f"/altpay/reminders/{CID}", json={"schedule": "firm"}).status_code == 200  # every 3 days overdue
    link = _link(client)
    paid_at = "2031-04-02T16:00:00Z"
    sched = client.post(
        "/altpay/scheduled-messages",
        json={
            "customer_id": CID,
            "contact_id": CONTACT,
            "channel": "email",
            "body": "Pay here",
            "send_at_utc": paid_at,
            "invoice_id": INV,
            "payment_link_id": link["link_id"],
        },
    )
    assert sched.status_code == 200, sched.text

    jump = client.post("/altpay/clock", json={"advance_days": 10}).json()  # 03-31 14:00 -> 04-10 14:00
    assert [m["status"] for m in jump["dispatched_scheduled_messages"]] == ["sent"]
    snap = client.get(f"/altpay/customers/{CID}/snapshot").json()
    assert snap["runtime_paid_by_invoice"][INV] == INV_OPEN_CENTS
    ql01702 = [
        t["occurred_at_utc"]
        for t in snap["touch_events"]
        if t["mechanism"] == "invoice_reminder" and t["invoice_id"] == INV and not t["is_historical"]
    ]
    assert ql01702 == ["2031-03-31T15:00:00Z"]  # before the payment: sent; 04-03, 04-06, 04-09: not
    others = [
        t
        for t in snap["touch_events"]
        if t["mechanism"] == "invoice_reminder" and t["invoice_id"] != INV and not t["is_historical"]
    ]
    assert any(t["occurred_at_utc"] > paid_at for t in others)  # the other open invoices keep their reminders


def test_a_crash_after_the_clock_moved_resumes_the_replay_on_startup(altpay_engine_factory, monkeypatch) -> None:
    """CORRECTNESS-09: the clock and the replay cursor are written together; a crash before the reminders
    of the interval went out leaves the cursor behind, and the next startup sends them (once)."""

    def reminders_of(snapshot):
        return sorted(
            t["occurred_at_utc"]
            for t in snapshot["touch_events"]
            if t["mechanism"] == "invoice_reminder" and not t["is_historical"]
        )

    _, control = altpay_engine_factory()  # what an uninterrupted jump sends
    control.advance_clock(advance_days=10)
    expected = reminders_of(control.get_customer_oltp_snapshot(CID))
    assert expected

    client, engine = altpay_engine_factory()  # a fresh state, the same jump, killed mid-replay

    real = type(engine)._send_builtin_reminders_in_tx

    def crash(self, conn, old_dt, new_dt):
        raise RuntimeError("process killed mid-replay")

    monkeypatch.setattr(type(engine), "_send_builtin_reminders_in_tx", crash)
    with pytest.raises(RuntimeError):
        engine.advance_clock(advance_days=10)
    monkeypatch.setattr(type(engine), "_send_builtin_reminders_in_tx", real)
    assert engine.get_clock()["current_utc"] == "2031-04-10T14:00:00Z"  # the clock moved
    assert reminders_of(engine.get_customer_oltp_snapshot(CID)) == []  # ...but nothing was replayed yet

    engine.initialize()  # restart
    resumed = reminders_of(engine.get_customer_oltp_snapshot(CID))
    assert resumed == expected  # exactly the reminders an uninterrupted jump sends, none skipped
    with engine.db.read_connection() as conn:
        assert conn.execute("SELECT 1 FROM state_meta WHERE key = 'clock_replay_from'").fetchone() is None
    engine.initialize()  # a second start sends nothing again
    assert reminders_of(engine.get_customer_oltp_snapshot(CID)) == resumed


def test_a_jump_after_an_interrupted_one_replays_from_the_older_cursor(altpay_engine_factory, monkeypatch) -> None:
    """CORRECTNESS-09: without a restart, the next jump starts from the unfinished cursor, not its own start."""
    client, engine = altpay_engine_factory()
    real = type(engine)._send_builtin_reminders_in_tx
    monkeypatch.setattr(
        type(engine),
        "_send_builtin_reminders_in_tx",
        lambda self, conn, a, b: (_ for _ in ()).throw(RuntimeError("killed")),
    )
    with pytest.raises(RuntimeError):
        engine.advance_clock(advance_days=3)
    monkeypatch.setattr(type(engine), "_send_builtin_reminders_in_tx", real)
    jump = engine.advance_clock(advance_days=1)
    sent = sorted(t["occurred_at_utc"] for t in jump["dispatched_reminders"] if t["customer_id"] == CID)
    assert sent and sent[0] == "2031-04-01T15:00:00Z"  # from the first jump's start (03-31), not 04-03
