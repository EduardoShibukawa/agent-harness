"""OKF policy and how-to answers (CON-002, CON-003), with this customer's live readiness notes."""

from __future__ import annotations

from typing import TYPE_CHECKING

from src.copilot.tools.base import ToolContext, fmt_money

if TYPE_CHECKING:
    from src.copilot.routing.frame import Frame

# The Frame's topic -> the rule answered (for policy, reminder ≡ schedule).
_RULE_OF_TOPIC = {
    "link": "payment_link",
    "plan": "payment_plan",
    "autopay": "autopay",
    "reminder": "reminders",
    "schedule": "reminders",
    "call": "call",
    "scheduled_msg": "scheduled_message",
    "sms": "sms",
    "email": "email",
}


def policy_topic(frame: "Frame") -> str | None:
    """Which rule a policy turn answers: the mechanism topic, or the general rule's subtopic (budget, touches)."""
    if frame.topic in _RULE_OF_TOPIC:
        return _RULE_OF_TOPIC[frame.topic]
    return frame.slots.policy_subtopic


def _rule_text(tctx: ToolContext, topic: str | None) -> str:
    """Answer OKF policy/how-to questions with live Gold/OLTP readiness notes."""
    ctx = tctx.ctx
    cust_name = ctx.customer_360["name"]
    currency = ctx.customer_360["currency"]

    if topic == "payment_link":
        email_contact = tctx.pick_best_email_contact()
        bounced_contacts = [c for c in ctx.contacts if c.get("email_bounced_at")]
        sms_consented = [c for c in ctx.contacts if c["sms_effective_consent"]]
        rec_parts: list[str] = []
        if email_contact:
            rec_parts.append(
                f"send it via **Email (`$0.01`)** to **{email_contact['name']}** ({email_contact['email']})"
            )
        if bounced_contacts:
            rec_parts.append(
                "avoid **"
                + ", ".join(f"{c['name']} ({c['email_bounced_at']})" for c in bounced_contacts)
                + "** because their email bounced"
            )
        if not sms_consented:
            rec_parts.append("note that **neither contact has SMS consent**, so SMS cannot be used")
        rec_sentence = f" For **{cust_name}**, you should " + " and ".join(rec_parts) + "." if rec_parts else ""
        return (
            f"Per AltPay payment-link rules: generating a **Payment Link** is **free ($0.00)**, must name one or more open "
            f"invoices of a single customer in **one currency**, and must equal the **exact total `outstanding` balance** on those "
            f"invoices right now. Creating the link alone does **not** notify the customer — the customer only sees it when you deliver it "
            f"in a message (**Email `$0.01`**, **SMS `$0.05`**, or **Scheduled Message**) or mention it on an **Outbound Call (`$2.00`)** "
            f"that someone answers.{rec_sentence}"
        )

    if topic == "payment_plan":
        return (
            f"Per AltPay payment-plan rules: creating a **Payment Plan** is **free ($0.00)** and must cover named open invoices of one customer "
            f"in **one currency**, with **2 to 6 instalments**, each at least **`200.00` in the invoice currency**, adding up to the **exact total "
            f"`outstanding` balance**, with due dates in strictly ascending order starting today (`{str(ctx.oltp_snapshot['current_utc'])[:10]}`) or later. The customer either "
            f"**accepts or declines**. Currently **{cust_name}** has **{fmt_money(ctx.effective_outstanding_cents, currency)}** open across "
            f"{len(ctx.open_invoices)} invoice(s)."
        )

    if topic == "autopay":
        enrolled = bool(ctx.oltp_snapshot["runtime_state"]["autopay_enrolled"])
        return (
            f"Per AltPay Auto-Pay rules: **Auto-Pay enrollment** is **free ($0.00)**, is offered to one contact on file, and the customer "
            f"either **accepts or declines**. Crucially, Auto-Pay applies **only to invoices issued after they accept** — it does not automatically "
            f"pay already-open invoices. Current status for **{cust_name}**: {'**enrolled** in Auto-Pay' if enrolled else '**not enrolled** in Auto-Pay'}."
        )

    if topic == "reminders":
        cur_sched = ctx.oltp_snapshot["runtime_state"]["reminder_schedule"]
        return (
            f"Per AltPay built-in reminder rules: **Built-in reminder emails** are **free ($0.00)** automated emails sent to the customer's "
            f"primary contact around the due date. Available schedules per customer: `off` (disabled), `gentle` (one email 7 days after due date), "
            f"`standard` (3 days before due date, on due date, then every 7 days while overdue — default for every customer), and `firm` (3 days before, "
            f"on due date, then every 3 days while overdue). Current schedule for **{cust_name}**: **`{cur_sched}`**."
        )

    if topic == "call":
        win_info = "; ".join(
            f"{c['name']} ({' '.join(filter(None, (c['timezone'], c['local_time_label'])))}: {'open' if c['call_available_now'] else 'closed'})"
            for c in ctx.contacts
        )
        return (
            f"Per AltPay call rules: an **Outbound Call** costs **`$2.00` per call** and is allowed only **Monday–Friday, 09:00–17:00 "
            f"in the contact's local time zone** with a phone number on file. A call ends as no answer, voicemail, a promise to pay, a dispute, "
            f"a refusal, or paid on the call. Any Payment Link, Payment Plan, or Auto-Pay offer named on the call reaches the customer **only if "
            f"someone picked up and talked**. Current contact windows for **{cust_name}**: {win_info}."
        )

    if topic == "scheduled_message":
        return (
            "Per AltPay scheduled-message rules: a **Scheduled Message** lets you schedule an **Email (`$0.01`)** or **SMS (`$0.05`)** for a future "
            "send time. It is **charged when it sends**, and all channel rules (SMS consent and `08:00–20:00` local time window) are enforced **at "
            "send time**, not when scheduled."
        )

    if topic == "sms":
        sms_info = "; ".join(
            f"{c['name']} ({'SMS consent' if c['sms_effective_consent'] else 'no SMS consent'}, {' '.join(filter(None, (c['timezone'], c['local_time_label'])))}: {'open' if c['sms_available_now'] else 'closed'})"
            for c in ctx.contacts
        )
        return (
            f"Per AltPay SMS rules: **SMS** costs **`$0.05` per message** and may be sent **only to contacts with active SMS consent** "
            f"between **08:00 and 20:00 in the contact's time zone** (any day). Sending outside consent causes complaints and opt-outs; outside the "
            f"window you can use a **Scheduled Message** for the next open `08:00+` slot. Contacts for **{cust_name}**: {sms_info}."
        )

    if topic == "email":
        email_info = "; ".join(
            f"{c['name']} (`{c['email']}`: {'valid' if c['email_valid'] else 'bounced ' + str(c['email_bounced_at'])})"
            for c in ctx.contacts
        )
        return (
            f"Per AltPay email rules: **Email** costs **`$0.01` per message** and can be sent to any contact on file. A stale address "
            f"bounces, still counts as a touch, and **the bounce is still charged (`$0.01`)**. Contacts for **{cust_name}**: {email_info}."
        )

    if topic == "budget":
        b = ctx.oltp_snapshot["budget"]
        return (
            f"**{fmt_money(b['remaining_cents'], '')} of $500.00** of this week's AltPay budget is left "
            f"({fmt_money(b['spent_cents'], '')} spent since Monday 00:00 UTC; unspent budget does not carry over).\n\n"
            f"Per AltPay budget rules, every paid mechanism draws from it: **Email `$0.01`**, **SMS `$0.05`**, "
            "**Outbound Call `$2.00`**, and **AltPay Model time at `$0.50` per 15 seconds** (rounded up per call on wall-clock time)."
        )

    if topic == "touches":
        st = ctx.oltp_snapshot["runtime_state"]
        wk = ctx.oltp_snapshot["manual_touches_this_week"]
        return (
            f"Per AltPay touch and complaint rules: a **Touch** is any contact attempt (email including bounces, SMS, outbound call even unanswered, or "
            f"built-in reminder). Sending an SMS without consent or **too many touches in a week (`> 2` manual touches)** triggers a **complaint** "
            f"(1st complaint revokes SMS consent and halves payment readiness; **2nd complaint causes the customer to leave Quellbrook permanently**). "
            f"For **{cust_name}**: **{wk}/2** manual touches this week, {st['complaints_count']} complaint(s), "
            + ("and they have **left Quellbrook** (churned)." if st["churned"] else "and they are still a customer.")
        )

    b = ctx.oltp_snapshot["budget"]
    return (
        f"Per AltPay budget rules: Quellbrook has a **`$500.00`/week budget** (Monday–Sunday, no rollover) covering **Email (`$0.01`)**, "
        f"**SMS (`$0.05`, consent + `08:00–20:00` local)**, **Scheduled Message** (charged/checked at send time), **Outbound Call (`$2.00`, Mon–Fri "
        f"`09:00–17:00` local)**, free **Payment Link** (exact `outstanding` in one currency), free **Payment Plan** (2–6 instalments >= 200.00), "
        f"free **Auto-Pay enrollment** (future invoices only), free **Built-in reminder emails** (`off`/`gentle`/`standard`/`firm`), and "
        f"**AI model time (`$0.50`/15s)**. Remaining budget this week: **{fmt_money(b['remaining_cents'])}**."
    )


def answer_policy_question(tctx: ToolContext, topic: str | None) -> str:
    """Answer OKF policy/how-to questions with live Gold/OLTP readiness notes.

    The collector reads a rule name ("Per AltPay payment-link rules:"), never a document's internal
    heading numbers (UX-27); the source documents stay traceable in a short source line and in the
    response's `okf_sources`."""
    sources = list(dict.fromkeys(c.doc_id for c in tctx.ctx.okf_chunks[:2])) or ["CON-002"]
    return f"{_rule_text(tctx, topic)}\n\n_Source: {', '.join(sources)}._"
