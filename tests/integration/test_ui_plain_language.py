"""Consolidated review, group 4: the collector UI speaks plainly and works for keyboard, screen-reader and phone users.

Targets the module-based workspace UI (src/copilot/ui/index.html + js/ + css/).
"""

from __future__ import annotations

import re
from pathlib import Path

from tests.ui.test_ui_js import DOM_SHIM, run_js

UI = Path(__file__).resolve().parent.parent.parent / "src" / "copilot" / "ui"
HTML = (UI / "index.html").read_text()
JS = {p.relative_to(UI).as_posix(): p.read_text() for p in (UI / "js").rglob("*.js")}
CSS = (UI / "css" / "tokens.css").read_text()
ALL_UI = "\n".join([HTML, CSS, *JS.values()])
HDRS = {"X-Customer-Id": "cus_iufrdrca"}
INTERNAL_ID_RE = re.compile(r"(?<![/\w])`?(?:con|pay|po|tch|inv|apr|lnk|pln|apo|rpay)_[a-z0-9]{4,}")


def test_g4_16_no_engineering_jargon_in_visible_ui() -> None:
    for jargon in ("DDIA", "OKF", "CON-00", "Gold export", "Gold:"):
        assert jargon not in ALL_UI, jargon
    # Mount the real approvalHistory, payouts, and activity views in Node DOM and verify internal IDs do not leak.
    rendered = run_js(
        DOM_SHIM
        + """
    const {approvalHistory} = await ui('components/approval.js');
    const {payouts} = await ui('views/payouts.js');
    const {activity} = await ui('views/activity.js');
    const detail = {
      as_of_date: '2031-03-31',
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD' },
      settlements: [{
        payment_id: 'pay_secret123', payout_id: 'po_secret456', invoice_number: 'QL-01702',
        paid_at: '2031-03-10', payout_date: '2031-03-12', is_settled_in_bank: true,
        gross_payment_cents: 10000, fee_cents: 100, fee_adjustment_cents: 0,
        refund_cents: 0, chargeback_cents: 0, net_settled_cents: 9900
      }],
      oltp: {
        touch_events: [],
        payment_links: [{ link_id: 'lnk_secret789', amount_cents: 10000, currency: 'USD', status: 'active' }],
        payment_plans: [], scheduled_messages: [], autopay_offers: [],
      }
    };
    const hist = approvalHistory([
      { approval_id: 'apr_secret000', state: 'consumed', created_at_utc: '2031-03-31T14:00:00Z', title: 'Send reminder' }
    ]);
    console.log(JSON.stringify({
      histText: hist.textContent,
      payoutsText: payouts(detail).textContent,
      activityText: activity(detail).textContent,
    }));
    """
    )
    assert "apr_secret000" not in rendered["histText"]
    assert "pay_secret123" not in rendered["payoutsText"] and "po_secret456" not in rendered["payoutsText"]
    assert "lnk_secret789" not in rendered["activityText"]


def test_g4_16_answers_and_approval_cards_hide_internal_ids(chat_app_factory) -> None:
    client = chat_app_factory()
    for i, msg in enumerate(
        (
            "How much of what they paid last month has reached our bank?",
            "What have we sent them so far, and did they respond?",
            "Send them a reminder for that oldest one.",
        )
    ):
        body = client.post("/chat", headers=HDRS, json={"message": msg, "conversation_id": f"g4-{i}"}).json()
        assert not INTERNAL_ID_RE.search(body["answer"]), body["answer"]
        pa = body.get("pending_approval")
        if pa:
            visible = " ".join([pa.get("title", ""), pa.get("summary", ""), *pa.get("warnings", [])])
            assert not INTERNAL_ID_RE.search(visible), visible
    # The card the UI reloads from history (the approval ledger) is humanized too.
    history = client.get("/api/customers/cus_iufrdrca/conversations/g4-2").json()
    stored = history["pending_approval"]
    assert not INTERNAL_ID_RE.search(" ".join([stored["title"], stored["summary"]]))
    # Approving still executes with the real IDs kept in the stored params.
    done = client.post("/chat", headers=HDRS, json={"message": "Approve action", "conversation_id": "g4-2"}).json()
    assert [a["tool"] for a in done["actions"]] == ["create_payment_link", "send_email"]
    assert not INTERNAL_ID_RE.search(done["answer"]), done["answer"]


def test_g4_17_accessibility_basics() -> None:
    # Mount the real conversation view and dialog component in Node DOM and assert live-region & focus-trap behavior.
    dom_check = run_js(
        DOM_SHIM
        + """
    const {conversation} = await ui('views/conversation.js');
    const {dialog} = await ui('components/dialog.js');
    const detail = {
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD' },
      invoices: [],
      oltp: { manual_touches_this_week: 0, budget: { remaining_cents: 50000 } }
    };
    const conv = conversation(detail, { customer: 'cus_iufrdrca', conversation: 'conv_1', draft: true }, {
      draft: () => '', saveDraft: () => {}, isCurrent: () => true, onMeta: () => {},
      navigate: () => {}, refreshSummaries: () => {}, refreshConversationContext: async () => detail,
    });
    const scroll = conv.querySelector('.chat-scroll');
    const transcript = conv.querySelector('.transcript');
    const textarea = conv.querySelector('textarea');

    const dlg = dialog('Accessibility test');
    const btn = document.createElement('button');
    dlg.content.append(btn);
    dlg.show();
    btn.focus();
    const tabTrapped = !dlg.node.dispatchEvent({ type: 'keydown', key: 'Tab', shiftKey: false });
    const focusedFirst = document.activeElement === dlg.node.querySelector('button');
    const wasOpen = dlg.node.open;
    dlg.node.close();

    console.log(JSON.stringify({
      textareaLabel: textarea?.attrs['aria-label'],
      transcriptRole: transcript?.attrs.role,
      transcriptLive: transcript?.attrs['aria-live'],
      scrollLive: scroll?.attrs['aria-live'] ?? null,
      dialogTag: dlg.node.tag,
      dialogLabelledBy: dlg.node.attrs['aria-labelledby'],
      wasOpen,
      tabTrapped,
      focusedFirst,
    }));
    """
    )
    assert dom_check["textareaLabel"] == "Message Copilot"
    assert dom_check["transcriptRole"] == "log" and dom_check["transcriptLive"] == "polite"
    # Only the turns list is a live region, never the scroll container (UX-09).
    assert dom_check["scrollLive"] is None
    assert dom_check["dialogTag"] == "dialog" and dom_check["dialogLabelledBy"].startswith("dialog-")
    assert dom_check["wasOpen"] is True and dom_check["tabTrapped"] is True and dom_check["focusedFirst"] is True
    assert 'class="skip"' in HTML


def test_g4_18_phone_width_never_scrolls_or_cuts_text() -> None:
    assert "@media (max-width: 640px)" in CSS
    assert re.search(r"\.message \{[^}]*overflow-wrap: anywhere", CSS)
    assert re.search(r"\.data-table td[^{]*\{[^}]*overflow-wrap: anywhere", CSS)


def test_g4_19_no_unpinned_cdn_and_no_unguarded_storage() -> None:
    assert "cdn.tailwindcss.com" not in HTML and '<script src="http' not in HTML
    for name, src in JS.items():
        for match in re.finditer(r"(?:local|session)Storage\.", src):
            before = src[: match.start()]
            assert before.rfind("try {") > before.rfind("}"), name


# --- UX-01 / UX-02 / UX-03: no internal IDs in answers or in what the customer receives ----------
BRIEF_QUESTIONS = (
    "How much do they owe right now, and how much of it is overdue?",
    "Which invoice is the oldest overdue?",
    "How much of what they paid last month has reached our bank?",
    "What have we sent them so far, and did they respond?",
    "How do I send them a payment link, and what are the rules?",
    "Send them a reminder for that oldest one.",
    "Approve",
    "And what does BRINDLECOVE Dental Group owe?",
    "Propose a 2-instalment payment plan for all open invoices",
    "Approve",
    "Offer them autopay",
    "SEND",  # third manual touch this week: a certain complaint needs the typed SEND (ARCH-17)
    "call them now",
)
ANY_ID_RE = re.compile(r"\b(?:inv|con|cus|tch|lnk|apr|pln|apo|sch)_[a-z0-9]+")
ALTPAY_URL_RE = re.compile(r"https://pay\.altpay\.local/\S+")


def test_brief_flow_never_shows_internal_ids(chat_app_factory, monkeypatch) -> None:
    client = chat_app_factory()
    engine = client.app.state.altpay_engine
    sent: list[str] = []
    real_send_email = engine._send_email_in_tx  # every email, also a link + email delivered in one transaction

    def recording_send_email(conn, **kwargs):
        sent.append(f"{kwargs.get('subject', '')}\n{kwargs['body']}")
        return real_send_email(conn, **kwargs)

    monkeypatch.setattr(engine, "_send_email_in_tx", recording_send_email)
    answers = []
    for msg in BRIEF_QUESTIONS:
        r = client.post("/chat", headers=HDRS, json={"message": msg, "conversation_id": "no-ids"})
        assert r.status_code == 200, r.text
        answers.append(r.json()["answer"])
    assert len(sent) == 3  # reminder, plan and Auto-Pay offer emails
    for text in [*answers, *sent]:
        visible = ALTPAY_URL_RE.sub("<url>", text)  # AltPay URLs carry their own id; that is allowed
        assert not ANY_ID_RE.search(visible), text
        assert "the payment link (" not in text and "touch ID: the touch" not in text, text
        assert "status=`" not in text and "call_open=" not in text, text
    assert "delivered, no reply yet" in answers[6]


# --- UX-04 / UX-05: collection status instead of "Healthy"; worklist order; totals on Overview ----
def test_collection_status_sidebar_worklist_and_overview_kpis(chat_app_factory) -> None:
    client = chat_app_factory()
    customers = client.get("/api/customers").json()["customers"]
    late = [c for c in customers if c["effective_overdue_cents"] > 0 and c["effective_max_days_past_due"] > 90]
    assert len(late) == 13  # the brief's 13 accounts more than 90 days late (one invoice each here)
    assert all(c["effective_max_days_past_due"] == 0 for c in customers if c["effective_overdue_cents"] == 0)
    assert "Healthy" not in ALL_UI
    mounted = run_js(
        DOM_SHIM
        + """
    const {collectionStatus, relationshipBadge} = await ui('format.js');
    const {sidebar} = await ui('components/sidebar.js');
    const {overview} = await ui('views/overview.js');
    const store = {
      get: () => ({
        customers: [{
          customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD',
          effective_overdue_cents: 317221, effective_outstanding_cents: 377906,
          effective_max_days_past_due: 95, churned: false, complaints_count: 1,
        }],
        customersError: null,
        route: { kind: 'account', customer: 'cus_iufrdrca' },
        fx: { USD_CAD: 1.37 },
        history: { items: [], loading: false, error: null },
        clock: '2031-03-31T14:00:00Z',
      }),
      subscribe: () => {},
    };
    const side = sidebar(store, {
      openSystem: () => {}, refresh: () => {}, onNew: () => {},
      historyActions: { filter: () => {}, load: () => {}, currentCustomer: () => 'cus_iufrdrca', updateMeta: async () => {}, announce: () => {} },
    });
    const ov = overview({
      as_of_date: '2031-03-31',
      clock: { current_utc: '2031-03-31T14:00:00Z' },
      effective_outstanding_cents: 377906,
      effective_overdue_cents: 317221,
      customer: { customer_id: 'cus_iufrdrca', name: 'Brindlecove Dental', currency: 'USD', settled_net_last_30_days_cents: 149873 },
      oldest_overdue_invoice: null,
      invoices: [],
      oltp: { runtime_state: { churned: false }, touch_events: [] },
    });
    console.log(JSON.stringify({
      status90: collectionStatus(95, 317221, 377906, false),
      badge: relationshipBadge({ churned: false, complaints_count: 1 }),
      sideOptions: side.root.querySelectorAll('option').map(o => [o.attrs.value, o.textContent]),
      sideText: side.root.textContent,
      hasKpis: Boolean(ov.querySelector('.kpis')),
      ovText: ov.textContent,
    }));
    """
    )
    assert mounted["status90"] == ["90+ days overdue", "bad"]
    assert mounted["badge"] == ["1 complaint(s)", "warning"]
    assert ["dpd", "Days late"] in mounted["sideOptions"]
    assert ["overdue", "Overdue $"] in mounted["sideOptions"]
    assert ["90", "90+ days"] in mounted["sideOptions"]
    assert "$3,172.21 USD" in mounted["sideText"]
    assert mounted["hasKpis"] is True
    assert "Outstanding" in mounted["ovText"] and "Net settled · 30d" in mounted["ovText"]
    assert ".kpis {" in CSS


# --- UX-15 / UX-11: plain labels in charts, history and previews ----------------------------------
def test_outreach_chart_history_and_preview_use_plain_text(chat_app_factory) -> None:
    client = chat_app_factory()
    body = client.post(
        "/chat",
        headers=HDRS,
        json={
            "message": "What have we sent them so far, and did they respond?",
            "conversation_id": "plain",
        },
    ).json()
    labels = [item["label"] for chart in body["charts"] for item in chart.get("items", [])]
    assert any(label.startswith("Built-in reminder email (") for label in labels), labels
    assert not any("invoice_reminder" in label for label in labels)
    preview = client.get("/api/customers/cus_iufrdrca/conversations").json()["conversations"][0]["last_message_preview"]
    assert preview.startswith("No reply") and "**" not in preview and "`" not in preview
    hist_text = run_js(
        DOM_SHIM
        + """
    const {approvalHistory} = await ui('components/approval.js');
    const node = approvalHistory([{approval_id: 'apr_1', state: 'consumed', created_at_utc: '2031-03-31T14:00:00Z', title: 'Reminder'}]);
    console.log(JSON.stringify(node.textContent));
    """
    )
    assert "Approved" in hist_text and "Claimed for execution" not in hist_text


# --- Act 3 (W3.2): every domain view, drawer and history row hides internal IDs -------------------
DL_IDS = ("inv", "con", "pln", "apo", "pay", "po", "tch", "apr", "lnk", "rpay", "sch")
DL_ID_RE = re.compile(r"\b(?:" + "|".join(DL_IDS) + r")_[a-z0-9]{4,}")


def test_domain_views_drawers_and_history_never_render_internal_ids():
    """Six domain views, both side drawers and the conversation history, each mounted with non-empty
    data whose every row carries a ledger-style ID. No ID may reach visible text, an aria-label or a
    title; the ID stays in a data attribute or a URL, never in what the collector reads."""
    mounts = run_js(
        DOM_SHIM
        + """
    const {overview} = await ui('views/overview.js');
    const {invoices, showInvoice} = await ui('views/invoices.js');
    const {contacts} = await ui('views/contacts.js');
    const {payouts} = await ui('views/payouts.js');
    const {activity} = await ui('views/activity.js');
    const {approvals} = await ui('views/approvals.js');
    const {conversationHistory} = await ui('components/history.js');
    global.window = { crypto: { randomUUID: () => 'req-1' } };
    global.fetch = async path => ({
      ok: true, status: 200, headers: { get: () => null },
      json: async () => ({ approvals: String(path).includes('failed') ? [] : [{
        approval_id: 'apr_secret010', state: 'open', created_at_utc: '2031-03-31T14:00:00Z',
        title: 'Email payment link', summary: 'Email Nerys Umber about QL-01702',
        conversation_id: 'conv_secret011', conversation_title: 'Payment terms',
        invoice_number: 'QL-01702', origin_tab: 'invoices', cost_cents: 1, attempt_count: 0,
      }] }),
    });
    const detail = {
      as_of_date: '2031-03-31',
      clock: { current_utc: '2031-03-31T14:00:00Z' },
      effective_outstanding_cents: 377906,
      effective_overdue_cents: 317221,
      customer: { customer_id: 'cus_secret000', name: 'Brindlecove Dental', currency: 'USD',
        settled_net_last_30_days_cents: 149873, open_invoice_count: 1, overdue_invoice_count: 1,
        segment: 'Dental', country: 'US', legacy_code: 'BRINDLE', avg_days_to_pay: 30, notes: 'note' },
      oldest_overdue_invoice: { invoice_id: 'inv_secret001', number: 'QL-01702', days_past_due: 45,
        effective_outstanding_cents: 189381, effective_is_overdue: true, aging_bucket: '31-60',
        issue_date: '2031-01-01', due_date: '2031-02-01', has_refund: false, has_chargeback: false },
      invoices: [{ invoice_id: 'inv_secret001', number: 'QL-01702', effective_is_overdue: true,
        aging_bucket: '31-60', effective_outstanding_cents: 189381, issue_date: '2031-01-01',
        due_date: '2031-02-01', days_past_due: 45, has_refund: false, has_chargeback: false }],
      contacts: [{ contact_id: 'con_secret002', name: 'Nerys Umber', role: 'billing',
        email: 'nerys@example.com', phone: '+1 555 0100', email_valid: true, sms_effective_consent: true,
        timezone: 'America/Denver', local_time_label: '09:00', sms_available_now: true,
        call_available_now: true, next_sms_window_utc: '2031-04-01T15:00:00Z',
        next_call_window_utc: '2031-04-01T15:00:00Z' }],
      settlements: [{ payment_id: 'pay_secret003', payout_id: 'po_secret004', invoice_number: 'QL-01500',
        paid_at: '2031-03-10', payout_date: '2031-03-12', is_settled_in_bank: true,
        gross_payment_cents: 100000, fee_cents: 2900, fee_adjustment_cents: 0, refund_cents: 0,
        chargeback_cents: 0, net_settled_cents: 97100 }],
      oltp: {
        current_utc: '2031-03-31T14:00:00Z', week_start: '2031-03-31', manual_touches_this_week: 1,
        budget: { remaining_cents: 50000 },
        runtime_state: { churned: false, complaints_count: 0, reminder_schedule: 'standard',
          autopay_enrolled: false, opted_out_sms: false },
        touch_events: [{ touch_id: 'tch_secret005', mechanism: 'invoice_reminder', status: 'delivered',
          outcome: 'ignored', cost_cents: 1, is_historical: 1, occurred_at_utc: '2031-03-29T14:00:00Z',
          summary: 'Reminder sent', week_start: '2031-03-31' }],
        payment_links: [{ link_id: 'lnk_secret006', amount_cents: 189381, currency: 'USD',
          status: 'active', created_at_utc: '2031-03-01T10:00:00Z' }],
        payment_plans: [{ plan_id: 'pln_secret007', instalments_json: '[{},{}]',
          total_amount_cents: 189381, currency: 'USD', status: 'active',
          created_at_utc: '2031-03-02T10:00:00Z' }],
        scheduled_messages: [{ scheduled_message_id: 'sch_secret008', channel: 'sms',
          send_at_utc: '2031-04-01T15:00:00Z', status: 'pending' }],
        autopay_offers: [{ offer_id: 'apo_secret009', status: 'offered',
          created_at_utc: '2031-03-03T10:00:00Z' }],
      },
    };
    const route = { customer: 'cus_secret000', tab: 'invoices', invoice: null };
    const nodes = {
      overview: overview(detail),
      invoices: invoices(detail, route, { filter: undefined, setFilter: () => {} }),
      contacts: contacts(detail, {}),
      payouts: payouts(detail),
      activity: activity(detail),
      approvals: approvals(detail, route, { signal: undefined, isCurrent: () => true }),
    };
    await new Promise(r => setTimeout(r, 20));
    showInvoice(detail, { ...route, invoice: 'QL-01702' }, { actions: {}, onInvoiceClose: () => {} });
    nodes.invoiceDrawer = document.body.children[document.body.children.length - 1];
    const reviewButton = nodes.contacts.querySelectorAll('button')
      .find(b => (b.textContent || '').trim() === 'Review contact');
    reviewButton.click();
    nodes.contactDrawer = document.body.children[document.body.children.length - 1];
    const history = conversationHistory({
      filter: () => {}, load: () => {}, currentCustomer: () => 'cus_secret000',
      updateMeta: async () => {}, announce: () => {},
    });
    history.render({
      route: { kind: 'account', customer: 'cus_secret000', tab: 'invoices' },
      history: { items: [{ conversation_id: 'conv_secret012', title: 'Payment terms',
        last_message_preview: 'No reply yet', invoice_number: 'QL-01702', origin_tab: 'invoices',
        pending_approval: { approval_id: 'apr_secret013' }, archived: false,
        last_message_at_utc: '2031-03-31T14:00:00Z' }],
        busy: false, more: false, error: null, q: '', includeArchived: false, offset: 0 },
      clock: '2031-03-31T14:00:00Z',
    });
    nodes.history = document.createElement('div');
    nodes.history.append(history.rows, history.status);
    const find = (node, pred) => !node || typeof node !== 'object' ? [] :
      [...(pred(node) ? [node] : []), ...(node.children ?? []).flatMap(c => find(c, pred))];
    const visible = name => find(nodes[name], n => true).flatMap(n => [
      typeof n.textContent === 'string' ? n.textContent : '',
      n.attrs?.['aria-label'] ?? '',
      n.attrs?.title ?? '',
    ]);
    console.log(JSON.stringify(Object.fromEntries(Object.keys(nodes).map(name => [name, visible(name)]))));
    """
    )
    assert set(mounts) == {
        "overview",
        "invoices",
        "contacts",
        "payouts",
        "activity",
        "approvals",
        "invoiceDrawer",
        "contactDrawer",
        "history",
    }
    for name, strings in mounts.items():
        leaks = sorted({match for text in strings for match in DL_ID_RE.findall(text)})
        assert leaks == [], f"{name} rendered internal IDs: {leaks}"
    # The mounts are not vacuous: each view actually rendered its content.
    joined = {name: " ".join(strings) for name, strings in mounts.items()}
    assert "Aging breakdown" in joined["overview"] and "$1,893.81 USD" in joined["overview"]
    assert "QL-01702" in joined["invoices"] and "QL-01702" in joined["invoiceDrawer"]
    assert "Nerys Umber" in joined["contacts"] and "Nerys Umber" in joined["contactDrawer"]
    assert "QL-01500" in joined["payouts"]
    assert "no reply yet" in joined["activity"]
    assert "Email payment link" in joined["approvals"]
    assert "Payment terms" in joined["history"]
