"""Draft plumbing shared by the HITL write tools: fatigue, frozen params, staleness, delivery notes.

A draft freezes everything the collector sees on the approval card in `params` (invoices and their
exact balances, contact, channel, send time, instalments, fatigue outcome). Approval executes exactly
those params. If any of them no longer holds at approval time, nothing is executed: the collector is
told why and gets a fresh draft built from the current account (ADR-003).
"""

from __future__ import annotations

import uuid
from datetime import date, timedelta
from typing import Any

from altpay.client import LedgerError, parse_utc_iso
from src.copilot.tools.base import ToolContext, fmt_money, local_time_label, touch_phrase

FATIGUE_TOOLS = {
    "send_payment_link_reminder",
    "place_outbound_call",
    "schedule_message",
    "propose_payment_plan",
    "offer_autopay",
}
# Bumped when the frozen `params` contract changes: older drafts are refused as out of date.
DRAFT_VERSION = 2
# Customer-facing AltPay pages (the payment-link URL comes from AltPay itself).
PLAN_URL = "https://pay.altpay.local/plans/{plan_id}"
AUTOPAY_URL = "https://pay.altpay.local/autopay/{offer_id}"
APPROVE_HINT = "Reply **Approve** (or click **Approve & execute**) to {verb}, or **Reject** to cancel."
SEND_HINT = "**Approve** is not enough for a touch that will cause a complaint: type **SEND** to {verb}, or **Reject** to cancel."


def approve_hint(verb: str, fatigue_warned: bool) -> str:
    """How to approve: a certain complaint or churn needs the typed SEND (ARCH-17)."""
    return (SEND_HINT if fatigue_warned else APPROVE_HINT).format(verb=verb)


_FATIGUE_SAYS = {
    "none": "causes no complaint",
    "complaint": "causes a complaint",
    "churn": "causes a second complaint and churns the customer",
}


def fatigue_level(manual_this_week: int, complaints_count: int) -> str:
    """'none' | 'complaint' | 'churn': the certain consequence of one more manual touch this week."""
    if manual_this_week < 2:
        return "none"
    return "churn" if complaints_count >= 1 else "complaint"


def fatigue_message(manual_this_week: int, complaints_count: int, week_start: str | None = None) -> str | None:
    """State the certain consequence of one more manual touch (the simulator is deterministic here:
    a 3rd manual touch in a week always complains, and a 2nd complaint always churns). `week_start`
    names another week (a scheduled send); None means this week."""
    level = fatigue_level(manual_this_week, complaints_count)
    if level == "none":
        return None
    week = "this week" if week_start is None else f"in the week of {week_start}"
    used = f"{manual_this_week} manual touches already used {week} (limit 2)"
    if level == "churn":
        return (
            f"{used}, and the customer has already complained once: this touch will cause a second complaint "
            "and churn the customer (customer lost for good; all outreach blocked)."
        )
    return (
        f"{used}: this touch will generate a complaint (SMS consent revoked, payment propensity halved). "
        "A second complaint would churn the customer."
    )


_MANUAL_MECHANISMS = {"email", "sms", "outbound_call"}


def _week_start(utc_iso: str) -> str:
    day = parse_utc_iso(utc_iso).date()
    return (day - timedelta(days=day.weekday())).isoformat()


def touch_week(tctx: ToolContext, at_utc: str | None = None) -> tuple[str, int, bool]:
    """(week_start, manual touches already in it, is it this week) for a send now or at `at_utc`.

    A scheduled send counts against the week it goes out in, not the week it was drafted (JUDGE-A-20)."""
    snap = tctx.ctx.oltp_snapshot
    this_week = str(snap.get("week_start") or _week_start(str(snap["current_utc"])))
    week = _week_start(at_utc) if at_utc else this_week
    at = at_utc or str(snap["current_utc"])
    # Messages already queued to go out before this one in the same week count too (JUDGE-A-26),
    # the same rule AltPay applies inside the send.
    queued = sum(
        1
        for m in snap.get("scheduled_messages") or []
        if m.get("status") == "pending" and _week_start(str(m["send_at_utc"])) == week and str(m["send_at_utc"]) <= at
    )
    if week == this_week:
        return week, int(snap["manual_touches_this_week"]) + queued, True
    count = sum(
        1
        for t in snap.get("touch_events") or []
        if t.get("week_start") == week
        and not int(t.get("is_historical") or 0)
        and t.get("mechanism") in _MANUAL_MECHANISMS
    )
    return week, count + queued, False


def _snapshot_fatigue(tctx: ToolContext, at_utc: str | None = None) -> tuple[int, int]:
    complaints = int((tctx.ctx.oltp_snapshot.get("runtime_state") or {}).get("complaints_count") or 0)
    return touch_week(tctx, at_utc)[1], complaints


def _fatigue_now(tctx: ToolContext, at_utc: str | None = None) -> str:
    return fatigue_level(*_snapshot_fatigue(tctx, at_utc))


def _fatigue_warnings(tctx: ToolContext, tool_name: str, at_utc: str | None = None) -> tuple[list[str], str]:
    week, _, current = touch_week(tctx, at_utc)
    msg = fatigue_message(*_snapshot_fatigue(tctx, at_utc), None if current else week)
    if msg and tool_name in FATIGUE_TOOLS:
        return [msg], f"\n\n> **Retention Warning:** {msg}"
    return [], ""


def _touch_week_params(tctx: ToolContext, at_utc: str | None) -> dict[str, Any]:
    week, count, current = touch_week(tctx, at_utc)
    return {"touch_week": {"week_start": week, "manual_touches": count, "current": current}}


def _is_churned(tctx: ToolContext) -> bool:
    return int(tctx.ctx.oltp_snapshot["runtime_state"]["churned"]) == 1


def _contact(tctx: ToolContext, contact_id: str | None) -> dict[str, Any] | None:
    if not contact_id:
        return None
    return next((c for c in tctx.ctx.contacts if c["contact_id"] == contact_id), None)


def _collectible(invs: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """Open invoices of one currency (the first one's): what a single link or plan can cover."""
    if not invs:
        return []
    cur = invs[0]["currency"]
    return [i for i in invs if i["currency"] == cur and int(i["effective_outstanding_cents"]) > 0]


def _freeze_invoices(invs: list[dict[str, Any]]) -> dict[str, Any]:
    """Freeze the invoices and the exact balances the card shows."""
    return {
        "invoice_ids": [i["invoice_id"] for i in invs],
        "invoice_numbers": [str(i["number"]) for i in invs],
        "invoice_amounts": {i["invoice_id"]: int(i["effective_outstanding_cents"]) for i in invs},
        "amount_cents": sum(int(i["effective_outstanding_cents"]) for i in invs),
        "currency": invs[0]["currency"] if invs else None,
    }


def _numbers(params: dict[str, Any]) -> str:
    return ", ".join(params.get("invoice_numbers") or []) or "the account"


def _still_open_targets(tctx: ToolContext, params: dict[str, Any]) -> list[dict[str, Any]] | None:
    """The draft's invoices that are still open (None when none are: the fresh draft picks again)."""
    open_by_id = {i["invoice_id"]: i for i in tctx.ctx.open_invoices}
    still = [open_by_id[iid] for iid in params.get("invoice_ids") or [] if iid in open_by_id]
    return still or None


def _contact_reasons(tctx: ToolContext, route: str, contact_id: str | None, name: str) -> list[str]:
    contact = _contact(tctx, contact_id)
    if contact is None:
        return [f"{name} is no longer a contact on file"]
    if route == "email" and not contact.get("email_valid"):
        return [f"{name}'s email address has bounced"]
    if route in {"sms", "scheduled_sms"} and not (contact.get("sms_effective_consent") and contact.get("phone")):
        return [f"{name} no longer has SMS consent"]
    if route == "sms" and not contact.get("sms_window_open"):
        return [
            f"{name}'s SMS window (08:00-20:00 their time) has closed; it is {contact['local_time_label']} for them now"
        ]
    if route == "call" and not contact.get("call_available_now"):
        return [
            f"{name}'s call window (Mon-Fri 09:00-17:00 their time) is closed; it is {contact['local_time_label']} "
            "for them now"
        ]
    return []


def draft_stale_reasons(tctx: ToolContext, pending: dict[str, Any], *, outreach: bool = True) -> list[str]:
    """Why an approved draft can no longer run exactly as shown (empty list = still valid)."""
    params = pending.get("params") or {}
    if params.get("draft_version") != DRAFT_VERSION:
        return ["it was drafted by an earlier version of the assistant"]
    ctx = tctx.ctx
    if outreach and _is_churned(tctx):
        return ["the customer has churned after 2 complaints, so all outreach is blocked"]

    reasons: list[str] = []
    by_id = {i["invoice_id"]: i for i in ctx.invoices}
    open_ids = {i["invoice_id"] for i in ctx.open_invoices}
    currency = params.get("currency") or ctx.customer_360["currency"]
    for iid, cents in (params.get("invoice_amounts") or {}).items():
        inv = by_id.get(iid)
        number = str(inv["number"]) if inv else "an invoice"
        if inv is None or iid not in open_ids:
            reasons.append(f"{number} has been paid in full since the draft")
        elif int(inv["effective_outstanding_cents"]) != int(cents):
            reasons.append(
                f"{number}'s open balance changed from {fmt_money(int(cents), currency)} to "
                f"{fmt_money(int(inv['effective_outstanding_cents']), currency)}"
            )

    route = str(params.get("route") or "")
    if route in {"email", "sms", "scheduled_sms", "call"}:
        reasons += _contact_reasons(
            tctx, route, params.get("contact_id"), str(params.get("contact_name") or "The contact")
        )

    now = parse_utc_iso(ctx.oltp_snapshot["current_utc"])
    send_at = params.get("send_at_utc")
    if send_at and parse_utc_iso(str(send_at)) <= now:
        when = local_time_label(str(send_at), (_contact(tctx, params.get("contact_id")) or {}).get("timezone"))
        reasons.append(f"the planned send time ({when}) has already passed")
    instalments = params.get("instalments") or []
    if instalments and date.fromisoformat(str(instalments[0]["due_date"])) < now.date():
        reasons.append(f"the first instalment date ({instalments[0]['due_date']}) is now in the past")

    shown = params.get("fatigue")
    if shown is not None:
        current = _fatigue_now(tctx, params.get("send_at_utc"))
        if current != shown:
            reasons.append(
                f"the touch count for the send week changed: the card said this touch {_FATIGUE_SAYS[shown]}, "
                f"now it {_FATIGUE_SAYS[current]}"
            )
    return reasons


def _delivery_note(touch: dict[str, Any], state: dict[str, Any] | None = None) -> str:
    said = touch_phrase(touch.get("status", ""), touch.get("outcome", ""))
    if state and int(state.get("churned") or 0) == 1 and touch.get("outcome") == "complaint":
        said += "; this was the second complaint, so the customer has churned"
    return said


def _idempotency_key(pending: dict[str, Any]) -> str:
    """Stable idempotency key derived from `approval_id` (`apr_<approval_id>`), passed to every write, so a
    retry of a failed approval replays what already ran instead of sending or charging twice."""
    explicit = pending.get("idempotency_key")
    if isinstance(explicit, str) and explicit.strip():
        return explicit.strip()
    aid = str(pending.get("approval_id") or "").strip()
    return f"apr_{aid}" if aid else f"apr_{uuid.uuid4().hex[:12]}"


def _deliver_offer_by_email(
    tctx: ToolContext,
    contact: dict[str, Any] | None,
    subject: str,
    body: str,
    fatigue: str | None = None,
    *,
    idempotency_key: str | None = None,
) -> tuple[dict[str, Any] | None, str]:
    """Deliver a plan / Auto-Pay offer by email ($0.01). The customer only answers once delivered (CON-003)."""
    if not contact or not contact.get("email_valid"):
        return None, (
            " It was **not delivered**: there is no valid (non-bounced) email for this contact, so it stays "
            "offered until you deliver it by SMS or mention it on an answered call."
        )
    res = tctx.altpay.send_email(
        customer_id=tctx.ctx.canonical_customer_id,
        contact_id=contact["contact_id"],
        subject=subject,
        body=body,
        confirm_fatigue=fatigue,
        idempotency_key=idempotency_key,
    )
    responses = res.get("offer_responses") or []
    status = responses[0]["status"] if responses else "offered"
    answer = {"offered": "no answer yet", "accepted": "accepted", "declined": "declined"}.get(status, status)
    return res, (
        f" Emailed to **{contact['name']}** ($0.01): {_delivery_note(res['touch'], res.get('customer_state'))}. "
        f"Customer response: **{answer}**."
    )


class PartialExecutionError(LedgerError):
    """AltPay refused a later step of an approved draft; `done` lists what already ran (ARCH-20)."""

    def __init__(self, err: LedgerError, done: list[dict[str, Any]]) -> None:
        super().__init__(err.status_code, err.detail)
        self.done = list(done)


def _partial_on_refusal(done: list[dict[str, Any]], step: Any) -> Any:
    """Run a later step; if AltPay refuses it, keep the earlier results instead of losing them."""
    try:
        return step()
    except LedgerError as err:
        raise PartialExecutionError(err, done) from err


def _draft(
    tool: str, title: str, summary: str, cost_cents: int, cid: str, warnings: list[str], params: dict[str, Any]
) -> dict[str, Any]:
    return {
        "approval_id": f"apr_{uuid.uuid4().hex[:12]}",
        "tool": tool,
        "title": title,
        "summary": summary,
        "cost_cents": cost_cents,
        "cost_label": fmt_money(cost_cents, ""),
        "customer_id": cid,
        "warnings": warnings,
        "params": {"draft_version": DRAFT_VERSION, **params},
    }
