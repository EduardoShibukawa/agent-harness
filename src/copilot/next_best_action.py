"""Judgment questions (ARCH-25): "Is it worth calling or emailing?", "Why haven't they paid?",
"What should I do next?", "Should we worry about the overdue balance?" (and the PT equivalents).

Answered deterministically from gold + AltPay facts: days past due and days since issue, how fast this
customer usually pays, what was sent and whether they answered, the contact windows open now, consent,
this week's touches (fatigue), the budget and the price of each mechanism. The answer gives one
recommendation with its reasons and says what the data shows and what it does not show: the export
records no reason for a late payment, so a cause is never invented.
"""

from __future__ import annotations

from datetime import date, timedelta
from typing import Any

from src.copilot.tools.base import ReadTool, ToolContext, fmt_money, mechanism_label

EMAIL_CENTS, SMS_CENTS, CALL_CENTS = 1, 5, 200
# A call is worth its $2.00 when the debt is old or the cheap channels went unanswered.
CALL_AFTER_DAYS_PAST_DUE = 30
CALL_AFTER_UNANSWERED_TOUCHES = 2


# Kinds that are judgments whatever else the sentence names; "verdict" yields to policy and specific reads.
STRONG_JUDGMENTS = frozenset({"why_unpaid", "channel", "next_step", "concern"})


def _days_between(a: str, b: str) -> int:
    return (date.fromisoformat(str(b)[:10]) - date.fromisoformat(str(a)[:10])).days


def collect_facts(tctx: ToolContext) -> dict[str, Any]:
    """Every fact the recommendation uses, from gold and the AltPay snapshot (no arithmetic on money)."""
    ctx = tctx.ctx
    c360 = ctx.customer_360
    snap = ctx.oltp_snapshot
    state = snap["runtime_state"]
    as_of = str(ctx.as_of_date)[:10]
    oldest = ctx.oldest_overdue_invoice
    touches = [t for t in snap["touch_events"]]
    manual = [t for t in touches if t["mechanism"] in {"email", "sms", "outbound_call"} and not t.get("is_historical")]
    replies = [
        t
        for t in touches
        if t["outcome"] in {"replied", "promise_to_pay", "paid", "paid_on_call", "dispute", "refused", "complaint"}
    ]
    since_reply = [
        t for t in touches if not replies or t["occurred_at_utc"] > max(r["occurred_at_utc"] for r in replies)
    ]
    unanswered = [t for t in since_reply if t["status"] != "bounced"]
    week_start = str(snap.get("week_start") or "")
    contacts = [
        {
            "name": c["name"],
            "role": c.get("role"),
            "email_valid": bool(c.get("email_valid")),
            "phone": bool(c.get("phone")),
            "sms_consent": bool(c.get("sms_effective_consent")),
            "local_time": c.get("local_time_label"),
            "call_available_now": bool(c.get("call_available_now")),
            "next_call_window_utc": c.get("next_call_window_utc"),
            "sms_available_now": bool(c.get("sms_available_now")),
        }
        for c in ctx.contacts
    ]
    return {
        "customer_name": c360["name"],
        "currency": c360["currency"],
        "as_of_date": as_of,
        "effective_outstanding_cents": ctx.effective_outstanding_cents,
        "effective_overdue_cents": ctx.effective_overdue_cents,
        "overdue_invoice_count": len(ctx.overdue_invoices),
        "oldest_overdue": (
            {
                "number": oldest["number"],
                "due_date": oldest["due_date"],
                "days_past_due": int(oldest["days_past_due"]),
                "days_since_issue": _days_between(oldest["issue_date"], as_of) if oldest.get("issue_date") else None,
                "effective_outstanding_cents": oldest["effective_outstanding_cents"],
            }
            if oldest
            else None
        ),
        "avg_days_to_pay": round(float(c360.get("avg_days_to_pay") or 0)),
        "paid_last_30_days_cents": int(c360.get("paid_last_30_days_cents") or 0),
        "disputed_or_refunded": any(i.get("has_refund") or i.get("has_chargeback") for i in ctx.invoices),
        "touches_total": len(touches),
        "replies": len(replies),
        "unanswered_since_last_reply": len(unanswered),
        "bounced": sum(1 for t in touches if t["status"] == "bounced"),
        "manual_touches_this_week": int(snap["manual_touches_this_week"]),
        "manual_touches_total": len(manual),
        "last_touch": (
            {"what": mechanism_label(touches[-1]["mechanism"]), "on": touches[-1]["occurred_at_utc"][:10]}
            if touches
            else None
        ),
        "week_start": week_start,
        "next_week_start": (date.fromisoformat(week_start) + timedelta(days=7)).isoformat() if week_start else None,
        "complaints_count": int(state["complaints_count"]),
        "churned": bool(int(state["churned"])),
        "autopay_enrolled": bool(int(state["autopay_enrolled"])),
        "pending_scheduled_messages": sum(
            1 for m in snap.get("scheduled_messages") or [] if m.get("status") == "pending"
        ),
        "open_payment_links": sum(
            1 for lk in snap.get("payment_links") or [] if lk.get("status") in {"created", "sent"}
        ),
        "budget_remaining_cents": int(snap["budget"]["remaining_cents"]),
        "prices_cents": {"email": EMAIL_CENTS, "sms": SMS_CENTS, "outbound_call": CALL_CENTS},
        "contacts": contacts,
    }


def _recommendation(f: dict[str, Any]) -> tuple[str, list[str], str | None]:
    """(headline, reasons, the request that drafts it) — a choice made only from the facts."""
    cur = f["currency"]

    def money(cents: int) -> str:
        return fmt_money(cents, cur)

    email_to = next((c for c in f["contacts"] if c["email_valid"]), None)
    phone_to = next((c for c in f["contacts"] if c["phone"] and c["call_available_now"]), None) or next(
        (c for c in f["contacts"] if c["phone"]), None
    )
    sms_to = next((c for c in f["contacts"] if c["sms_consent"] and c["phone"]), None)
    oldest = f["oldest_overdue"]
    reasons: list[str] = []
    if f["churned"]:
        return (
            "Nothing to send: the customer churned after two complaints, so AltPay blocks every outreach.",
            [],
            None,
        )
    if not oldest:
        return (
            f"Nothing is overdue ({money(f['effective_outstanding_cents'])} open, not yet due): let the built-in "
            "reminders (free) do the work; no paid touch is needed.",
            [],
            None,
        )
    if f["manual_touches_this_week"] >= 2:
        outcome = "churn the customer" if f["complaints_count"] >= 1 else "cause a complaint"
        return (
            f"**Wait until {f['next_week_start']}** (next Monday). They already had {f['manual_touches_this_week']} manual "
            f"touches this week, so one more now would certainly {outcome}; the built-in reminders (free) keep going.",
            ["Fatigue rule: the 3rd manual touch in a week is a complaint, a 2nd complaint loses the customer."],
            None,
        )
    old_debt = oldest["days_past_due"] > CALL_AFTER_DAYS_PAST_DUE
    ignored = f["unanswered_since_last_reply"] >= CALL_AFTER_UNANSWERED_TOUCHES and f["manual_touches_total"] > 0
    within_habit = oldest["days_since_issue"] is not None and oldest["days_since_issue"] <= f["avg_days_to_pay"]
    want_call = phone_to is not None and (old_debt or ignored or email_to is None)
    if want_call and phone_to is not None and f["budget_remaining_cents"] >= CALL_CENTS:
        when = (
            "now (their line is open)"
            if phone_to["call_available_now"]
            else f"when their window opens (Mon–Fri 09:00–17:00 local; it is {phone_to['local_time']} for them now)"
        )
        headline = f"**Call {phone_to['name']}** ($2.00) {when}, and name a payment link on the call."
        if old_debt:
            reasons.append(
                f"{oldest['number']} is {oldest['days_past_due']} days past due: past the point where reminders alone tend to work."
            )
        if ignored:
            reasons.append(f"{f['unanswered_since_last_reply']} touches since their last reply went unanswered.")
        if email_to is None:
            reasons.append("No contact has a working email address.")
        reasons.append(
            f"$2.00 is small next to {money(f['effective_overdue_cents'])} overdue, and a live answer is the only way to learn why."
        )
        return headline, reasons, "Call them"
    if email_to is not None and f["budget_remaining_cents"] >= EMAIL_CENTS:
        headline = (
            f"**Email {email_to['name']} a payment link** ($0.01) for {oldest['number']} "
            f"({money(oldest['effective_outstanding_cents'])}); keep the $2.00 call for when that goes unanswered."
        )
        reasons.append(
            f"{oldest['number']} is {oldest['days_past_due']} days past due ({money(f['effective_overdue_cents'])} overdue in total)."
        )
        if within_habit:
            reasons.append(
                f"It was issued {oldest['days_since_issue']} days ago and they usually pay {f['avg_days_to_pay']} days after "
                "an invoice is issued, so by their own history it is not yet unusually late."
            )
        reasons.append(
            "An email carries the exact-amount link, so they can pay in one click; it costs 200× less than a call."
        )
        if phone_to and not phone_to["call_available_now"]:
            reasons.append(
                f"A call would have to wait anyway: it is {phone_to['local_time']} for {phone_to['name']}, outside Mon–Fri 09:00–17:00."
            )
        return headline, reasons, "Send them a reminder for the oldest invoice"
    if sms_to is not None:
        return (
            f"**Text {sms_to['name']}** ($0.05) with a payment link.",
            ["SMS is the only open channel with consent."],
            "Text them a reminder",
        )
    return (
        "No paid channel is usable right now (budget, contact data or windows); let the built-in reminders run.",
        [],
        None,
    )


def _shows_and_not(f: dict[str, Any]) -> tuple[list[str], str]:
    cur = f["currency"]
    oldest = f["oldest_overdue"]
    shows = []
    if oldest:
        line = f"**{oldest['number']}** ({fmt_money(oldest['effective_outstanding_cents'], cur)}) was due {oldest['due_date']} and is {oldest['days_past_due']} days past due"
        if oldest["days_since_issue"] is not None:
            line += f"; it was issued {oldest['days_since_issue']} days ago and they usually pay {f['avg_days_to_pay']} days after issue"
        shows.append(line + ".")
    if f["paid_last_30_days_cents"]:
        shows.append(
            f"They are still paying: {fmt_money(f['paid_last_30_days_cents'], cur)} came in over the last 30 days."
        )
    else:
        shows.append("No payment came in over the last 30 days.")
    if f["touches_total"]:
        replied = f"they replied to {f['replies']}" if f["replies"] else "they have not replied to any"
        bounced = f", {f['bounced']} bounced" if f["bounced"] else ""
        shows.append(
            f"{f['touches_total']} touches so far ({replied}{bounced}); the last was a {f['last_touch']['what'].lower()} on {f['last_touch']['on']}."
        )
    if f["disputed_or_refunded"]:
        shows.append("The billing data flags a refund or chargeback on this account.")
    if f["complaints_count"]:
        shows.append(
            f"They complained {f['complaints_count']} time(s): one more complaint loses the customer for good."
        )
    not_shown = (
        "The export records no reason for a late payment (no dispute note, no promise, no cash-flow data), so I can't "
        "tell you *why*; only the customer can, and a call that gets answered is the way to ask."
    )
    return shows, not_shown


def _assessment(f: dict[str, Any]) -> tuple[str, list[str]]:
    """ "How concerned should I be?" answered from the figures: a level and the facts that set it."""
    cur = f["currency"]
    oldest = f["oldest_overdue"]
    if f["churned"]:
        return "**How concerned to be: the customer is lost.** Two complaints churned them; AltPay blocks outreach.", []
    if not oldest:
        return (
            f"**How concerned to be: not at all.** Nothing is overdue "
            f"({fmt_money(f['effective_outstanding_cents'], cur)} open, not yet due)."
        ), []
    dpd = int(oldest["days_past_due"])
    since = oldest["days_since_issue"]
    within_habit = since is not None and since <= f["avg_days_to_pay"]
    paying = int(f["paid_last_30_days_cents"]) > 0
    if within_habit and dpd <= CALL_AFTER_DAYS_PAST_DUE and paying:
        level = "low"
    elif dpd <= 60 or within_habit:
        level = "moderate"
    else:
        level = "high"
    facts = [
        f"{fmt_money(f['effective_overdue_cents'], cur)} of {fmt_money(f['effective_outstanding_cents'], cur)} is overdue "
        f"across {f['overdue_invoice_count']} invoice(s); the oldest, **{oldest['number']}**, is {dpd} days past due.",
    ]
    if since is not None:
        facts.append(
            f"It was issued {since} days ago and they usually pay {f['avg_days_to_pay']} days after issue, so "
            + (
                "by their own history it is not yet unusually late."
                if within_habit
                else "it is later than they usually pay."
            )
        )
    facts.append(
        f"They paid {fmt_money(f['paid_last_30_days_cents'], cur)} over the last 30 days."
        if paying
        else "No payment came in over the last 30 days."
    )
    if f["complaints_count"]:
        facts.append(
            f"They complained {f['complaints_count']} time(s): one more complaint loses the customer for good."
        )
    return f"**How concerned to be: {level}.**", facts


def next_best_action_answer(tctx: ToolContext, facts: dict[str, Any] | None = None) -> str:
    f = facts or collect_facts(tctx)
    kind = (tctx.frame.slots.judgment_kind if tctx.frame is not None else None) or "next_step"
    headline, reasons, request = _recommendation(f)
    shows, not_shown = _shows_and_not(f)
    channels = (
        "Prices: email $0.01, SMS $0.05 ("
        + ("a contact has consent" if any(c["sms_consent"] for c in f["contacts"]) else "no contact has SMS consent")
        + f"), call $2.00; {fmt_money(f['budget_remaining_cents'], '')} of this week's budget is left; "
        f"{f['manual_touches_this_week']}/2 manual touches used this week."
    )
    parts = []
    if kind in {"concern", "verdict"}:
        # A judgment on the situation: answer how concerned to be from the figures first (SYN-01), then
        # what to do about it.
        level, assessed = _assessment(f)
        parts.append(level)
        if assessed:
            parts.append("**What the data shows:**\n" + "\n".join(f"- {a}" for a in assessed))
        parts.append(f"**Recommended next step:** {headline}")
        if reasons:
            parts.append("**Why:**\n" + "\n".join(f"- {r}" for r in reasons))
    elif kind == "why_unpaid":
        parts.append("**What the data shows:**\n" + "\n".join(f"- {s}" for s in shows))
        parts.append(f"**What it doesn't show:** {not_shown}")
        parts.append(f"**Recommended next step:** {headline}")
    else:
        parts.append(f"**Recommendation:** {headline}")
        if reasons:
            parts.append("**Why:**\n" + "\n".join(f"- {r}" for r in reasons))
        parts.append("**What the data shows:**\n" + "\n".join(f"- {s}" for s in shows))
    parts.append(f"_{channels}_")
    if request:
        parts.append(f'Say "{request}" and I\'ll draft it for your approval; nothing is sent until you approve.')
    return "\n\n".join(parts)


class GetNextBestActionFactsTool(ReadTool):
    name = "get_next_best_action_facts"
    description = (
        "Read the facts a collection judgment needs (days past due, payment habit, touches and replies, contact "
        "windows, consent, fatigue this week, budget, mechanism prices) and the deterministic recommendation."
    )

    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        facts = collect_facts(tctx)
        headline, reasons, _ = _recommendation(facts)
        return {**facts, "recommendation": headline, "reasons": reasons}

    def format_answer(self, tctx: ToolContext) -> str:
        return next_best_action_answer(tctx)
