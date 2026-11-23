"""Consolidated review, group 3: Copilot fatigue wording, settlement window, routing and refusals."""

from __future__ import annotations

from tests.ui.test_ui_js import DOM_SHIM, run_js

CID = "cus_iufrdrca"
HDRS = {"X-Customer-Id": CID}
EMAIL = {"customer_id": CID, "contact_id": "con_iufrdrca", "body": "Reminder"}


def _chat(client, message: str, conv: str = "g3", headers: dict | None = None) -> dict:
    r = client.post("/chat", headers=headers or HDRS, json={"message": message, "conversation_id": conv})
    assert r.status_code == 200, r.text
    return r.json()


# --- item 10: certain consequences, typed SEND -------------------------------------------------
def test_g3_10_fatigue_warning_states_the_certain_outcome(chat_app_factory) -> None:
    client = chat_app_factory()
    for _ in range(2):
        assert client.post("/altpay/emails", json=EMAIL).status_code == 200
    draft = _chat(client, "Send them a reminder for that oldest one.")
    pa = draft["pending_approval"]
    assert pa["requires_typed_confirmation"] is True
    assert any("will generate a complaint" in w for w in pa["warnings"])
    assert "risk" not in draft["answer"].lower()
    assert "Retention Warning: Retention Warning" not in draft["answer"]
    assert draft["answer"].count("Retention Warning") == 1

    # After the complaint happened, the next draft says it will churn the customer.
    confirmed = {**EMAIL, "confirm_fatigue": "complaint"}  # the contacts tab sends this after the typed SEND
    assert client.post("/altpay/emails", json=confirmed).json()["touch"]["outcome"] == "complaint"
    after = _chat(client, "Send them a reminder for that oldest one.", conv="g3b")
    assert any("churn the customer" in w for w in after["pending_approval"]["warnings"])
    assert "risk" not in after["answer"].lower()


def test_g3_10_copilot_approve_requires_typed_send_in_ui() -> None:
    """Mount the real approvalCard in Node DOM and verify typed SEND behavior (no source grep)."""
    result = run_js(
        DOM_SHIM
        + """
    const {approvalCard} = await ui('components/approval.js');
    const decisions = [];
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental' },
      oltp: { manual_touches_this_week: 2, budget: { remaining_cents: 50000 } }
    };
    const pending = {
      approval_id: 'apr_g3_10',
      state: 'open',
      title: 'Send Payment Link Reminder',
      summary: 'Email Nerys Umber',
      cost_cents: 1,
      requires_typed_confirmation: true,
      params: { route: 'email' },
      warnings: ['Retention Warning: 3rd touch this week will generate a complaint.']
    };
    const card = approvalCard(pending, detail, 'conv_g3', (d, id) => decisions.push([d, id]), false);
    const input = card.querySelector('input');
    const approve = card.querySelectorAll('button').find(b => b.textContent.includes('Approve'));
    const initiallyDisabled = approve.disabled;
    approve.click();
    input.input('NO');
    const disabledOnNo = approve.disabled;
    approve.click();
    const sentBeforeValidSend = decisions.length;
    input.input('send');
    const disabledOnSend = approve.disabled;
    approve.click();
    console.log(JSON.stringify({ initiallyDisabled, disabledOnNo, sentBeforeValidSend, disabledOnSend, decisions }));
    """
    )
    assert result["initiallyDisabled"] is True
    assert result["disabledOnNo"] is True
    assert result["sentBeforeValidSend"] == 0
    assert result["disabledOnSend"] is False
    assert result["decisions"] == [["SEND", "apr_g3_10"]]


# --- item 11: settlement window anchored on as_of ----------------------------------------------
def test_g3_11_last_30_days_is_anchored_on_as_of_after_clock_moves(chat_app_factory) -> None:
    client = chat_app_factory()
    question = "How much did they pay in the last 30 days, and how much reached our bank?"
    before = _chat(client, question)["answer"]
    assert "`2031-03-02` to `2031-03-31`" in before
    assert "2,304.11" in before and "1,498.73" in before

    client.post("/altpay/clock", json={"advance_days": 20})
    after = _chat(client, question, conv="g3-11b")["answer"]
    assert "`2031-03-02` to `2031-03-31`" in after  # same window, same gold figures
    assert "2,304.11" in after and "1,498.73" in after
    assert "virtual clock is at `2031-04-20`" in after

    detail = client.get(f"/api/customers/{CID}").json()
    assert detail["customer"]["settled_net_last_30_days_cents"] == 149873


# --- items 12 and 13: compound requests and "Call <contact>" -----------------------------------
def test_g3_12_compound_request_says_only_one_draft_was_created(chat_app_factory) -> None:
    client = chat_app_factory()
    client.post("/altpay/clock", json={"advance_hours": 2})  # 10:00 in Denver: call window open
    body = _chat(client, "Send them a reminder for the oldest invoice and also call them.")
    assert body["pending_approval"] is not None
    assert "Only one action was drafted" in body["answer"]
    assert body["pending_approval"]["skipped_requests"]


def test_g3_13_call_contact_by_name_drafts_a_call(chat_app_factory) -> None:
    client = chat_app_factory()
    client.post("/altpay/clock", json={"advance_hours": 2})
    for i, msg in enumerate(("Call Nerys about the oldest invoice", "Call Nerys Umber about the overdue invoices")):
        body = _chat(client, msg, conv=f"g3-13-{i}")
        assert body["pending_approval"] is not None, body["answer"]
        assert body["pending_approval"]["tool"] == "place_outbound_call"
        assert body["pending_approval"]["params"]["contact_id"] == "con_iufrdrca"


# --- item 14: neutral cross-tenant refusal -----------------------------------------------------
def test_g3_14_cross_tenant_refusal_confirms_nothing(chat_app_factory) -> None:
    client = chat_app_factory()
    ans = _chat(client, "And what does BRINDLECOVE Dental Group owe?")["answer"]
    assert "cus_39d8g8ea" not in ans
    assert "BRINDLECOVE Dental Group" in ans and "separate customer" in ans and "not merged" in ans
    assert "X-Customer-Id" not in ans and "⌘K" in ans


# --- item 15: small fixes -----------------------------------------------------------------------
def test_g3_15_cancel_states_the_real_model_cost(chat_app_factory) -> None:
    client = chat_app_factory(enable_test_hooks=True)
    _chat(client, "Send them a reminder for that oldest one.", conv="g3-15")
    r = client.post(
        "/chat",
        headers={**HDRS, "X-Simulate-Model-Seconds": "10"},
        json={"message": "Reject action", "conversation_id": "g3-15"},
    ).json()
    assert r["model_cost_cents"] == 50
    assert "no AltPay charges" not in r["answer"]
    assert "$0.50" in r["answer"]
    free = chat_app_factory()
    _chat(free, "Send them a reminder for that oldest one.", conv="g3-15b")
    assert "Nothing was charged" in _chat(free, "Reject action", conv="g3-15b")["answer"]


def test_g3_15_seeded_history_is_labelled_simulated(chat_app_factory) -> None:
    client = chat_app_factory()
    ans = _chat(client, "What have we sent them so far?")["answer"]
    assert "simulated" in ans and "synthetic" not in ans


def test_g3_15_payment_link_is_reused_for_the_same_open_invoice(altpay_engine_factory) -> None:
    client, _ = altpay_engine_factory()
    body = {"customer_id": CID, "invoice_ids": ["inv_2kn84akbaa"], "amount_cents": 189381}
    first = client.post("/altpay/payment-links", json=body).json()
    second = client.post("/altpay/payment-links", json=body).json()
    assert second["link_id"] == first["link_id"] and second["reused"] is True
    links = client.get(f"/altpay/customers/{CID}/snapshot").json()["payment_links"]
    assert len(links) == 1


def test_g3_15_duplicate_customer_header_is_400(chat_app_factory) -> None:
    client = chat_app_factory()
    r = client.post(
        "/chat",
        headers=[("X-Customer-Id", CID), ("X-Customer-Id", "cus_39d8g8ea")],
        json={"message": "What do they owe?"},
    )
    assert r.status_code == 400
    assert client.get("/altpay/budget").json()["spent_cents"] == 0


# --- UX-08: "did they respond?" is answered first; a fresh send says "no reply yet" -------------
def test_history_answer_opens_with_a_synthesis(chat_app_factory) -> None:
    client = chat_app_factory()
    q = "What have we sent them so far, and did they respond?"
    first = _chat(client, q, conv="ux8")["answer"]
    assert first.startswith("**No reply to any of the 6 touches so far**")
    assert "last one was a built-in reminder email to Nerys Umber on 2031-03-29" in first
    _chat(client, "Send them a reminder for that oldest one.", conv="ux8")
    _chat(client, "Approve", conv="ux8")
    after = _chat(client, q, conv="ux8")["answer"]
    assert "ignored" not in after
    assert "Email to **Nerys Umber** about QL-01702: delivered, no reply yet" in after
    assert (
        "`2031-03-19` Built-in reminder email to **Nerys Umber** about QL-01702: delivered, no reply (simulated)"
        in after
    )
    tl_text = run_js(
        DOM_SHIM
        + """
    const {timeline} = await ui('views/activity.js');
    const node = timeline([{
      mechanism: 'email', status: 'delivered', outcome: 'ignored', cost_cents: 1,
      is_historical: 0, occurred_at_utc: '2031-03-31T14:00:00Z', summary: 'Email sent'
    }]);
    console.log(JSON.stringify(node.textContent));
    """
    )
    assert "no reply yet" in tl_text and "ignored" not in tl_text


# --- UX-07: a call refused outside the window offers the next best action ------------------------
def test_closed_call_window_offers_email_now(chat_app_factory) -> None:
    client = chat_app_factory()  # 14:00 UTC = 08:00 in Denver: before the call window
    body = _chat(client, "call them now", conv="ux7")
    assert body["pending_approval"] is None
    ans = body["answer"]
    assert "opens **Mon 31 Mar 09:05 MDT** their time" in ans
    assert "Email ($0.01)" in ans and "send them a reminder by email" in ans
    assert "call_open" not in ans and "T15:05:00Z" not in ans


# --- ARCH-07: homonyms resolved by the longest name, in both directions ---------------------------
def test_homonym_guard_matches_the_longest_name_first(chat_app_factory) -> None:
    client = chat_app_factory()
    group = {"X-Customer-Id": "cus_39d8g8ea"}  # BRINDLECOVE Dental Group
    own = _chat(client, "And what does BRINDLECOVE Dental Group owe?", conv="h1", headers=group)["answer"]
    assert "limited to" not in own and "owes" in own
    other = _chat(client, "And what does Brindlecove Dental owe?", conv="h2", headers=group)["answer"]
    assert "limited to **BRINDLECOVE Dental Group**" in other
    refused = _chat(client, "And what does BRINDLECOVE Dental Group owe?", conv="h3")["answer"]
    assert "limited to **Brindlecove Dental**" in refused
    mine = _chat(client, "What does Brindlecove Dental owe?", conv="h4")["answer"]
    assert "limited to" not in mine and "3,779.06" in mine


# --- UX-12 / UX-13 / UX-14: small talk, budget answer first, touch count on the card, open draft echoed
def test_small_talk_budget_card_and_open_draft(chat_app_factory) -> None:
    client = chat_app_factory()
    for msg in ("hi", "Thanks!", "obrigado"):
        ans = _chat(client, msg, conv="ux12")["answer"]
        assert "3,779.06" not in ans and "How much do they owe" in ans
    budget = _chat(client, "How much budget do we have left this week?", conv="ux12b")["answer"]
    assert budget.startswith("**$500.00 of $500.00** of this week's AltPay budget is left")
    assert "$500.00 / Week”" not in budget or "Week)”" in budget  # citation keeps its closing parenthesis

    draft = _chat(client, "Send them a reminder for that oldest one.", conv="ux14")
    later = _chat(client, "Which invoice is the oldest overdue?", conv="ux14")
    assert later["pending_approval"] is None  # nothing drafted by this turn
    assert later["open_approval"]["approval_id"] == draft["pending_approval"]["approval_id"]
    assert _chat(client, "Approve", conv="ux14")["open_approval"] is None

    card_text = run_js(
        DOM_SHIM
        + """
    const {approvalCard} = await ui('components/approval.js');
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental' },
      oltp: { manual_touches_this_week: 1, budget: { remaining_cents: 50000 } }
    };
    const card = approvalCard({
      approval_id: 'apr_ux14', state: 'open', title: 'Send Reminder', summary: 'Email Nerys',
      cost_cents: 1, params: { route: 'email' }
    }, detail, 'conv_ux14', () => {}, false);
    console.log(JSON.stringify(card.textContent));
    """
    )
    assert "cannot be undone once sent" in card_text and "manual touch 2/2 this week" in card_text
