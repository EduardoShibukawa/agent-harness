"""Turning a staged draft into the card the collector decides on, issued into the approval ledger.

Budget warning, typed-SEND flag for a certain complaint or churn, the actions a compound request also
asked for, humanized text; then the server issues it into the copilot's append-only approval ledger,
the only source of executable drafts (ADR-003 HITL)."""

from __future__ import annotations

from typing import Any

from altpay.client import AltPayClient
from common.money import fmt_money
from src.copilot.intent import draft_decision_hint, requires_typed_send
from src.copilot.presentation import humanize_ids
from src.copilot.store import CopilotStore

WRITE_TOOL_LABELS = {
    "send_payment_link_reminder": "a payment-link reminder",
    "place_outbound_call": "an outbound call",
    "schedule_message": "a scheduled message",
    "propose_payment_plan": "a payment plan",
    "offer_autopay": "an Auto-Pay offer",
    "set_reminder_schedule": "a reminder-schedule change",
}


def open_draft_kept_answer(open_draft: dict[str, Any], requested: dict[str, Any]) -> str:
    """A new action asked for while a draft is open (ARCH-39): nothing new is drafted and the open draft
    stays approvable. A draft is never replaced behind the collector's back."""
    title = str(open_draft.get("title") or "the open draft")
    wanted = WRITE_TOOL_LABELS.get(str(requested.get("tool") or ""), "that action")
    failed = open_draft.get("state") == "failed"
    status = "is waiting for **Try again** after a failed attempt" if failed else "is still waiting for your decision"
    return (
        f"**Nothing new was drafted.** This conversation already has an open draft, **{title}**, which {status}. "
        f"To keep one decision at a time, decide it first ({draft_decision_hint(open_draft)}), then ask for "
        f"{wanted} again."
    )


def typed_send_refusal(pending: dict[str, Any]) -> str:
    """Answer to a plain approval of a draft that will certainly cause a complaint or churn."""
    churn = (pending.get("params") or {}).get("fatigue") == "churn"
    outcome = (
        "churn the customer (a second complaint: customer lost for good)" if churn else "make the customer complain"
    )
    return (
        f"**Not sent.** {pending.get('title') or 'This draft'} will {outcome}, so a plain approval is not enough. "
        "Type **SEND** to confirm, or **Reject** to cancel. The draft is still open and nothing was sent."
    )


def issue_draft_card(
    *,
    altpay: AltPayClient,
    copilot: CopilotStore,
    pending: dict[str, Any],
    answer: str,
    requested_tools: tuple[str, ...],
    ctx: Any,
    customer_id: str,
    conversation_id: str,
) -> tuple[dict[str, Any], str]:
    """(the issued draft as stored, the answer with its notes)."""
    remaining = int(altpay.get_budget()["remaining_cents"])
    draft_cost = int(pending.get("cost_cents") or 0)
    if draft_cost > remaining:
        note = (
            f"Insufficient weekly budget: this action costs {fmt_money(draft_cost)} but only "
            f"{fmt_money(remaining)} remains this week. Approving it will be refused until the budget resets."
        )
        pending = {**pending, "warnings": [*(pending.get("warnings") or []), note]}
        answer = f"{answer}\n\n> **Budget Warning:** {note}"
    if requires_typed_send(pending):
        # A certain complaint or churn (frozen in the draft) needs the typed SEND, like the contacts tab.
        pending = {**pending, "requires_typed_confirmation": True}
    # One open draft per conversation: say so when the collector asked for more than one action.
    skipped = [t for t in requested_tools if t != pending.get("tool")]
    if skipped:
        labels = ", ".join(WRITE_TOOL_LABELS.get(t, t) for t in skipped)
        answer = (
            f"{answer}\n\n> **Only one action was drafted.** You also asked for: {labels}. "
            "Approve or reject this draft first, then ask for the next one."
        )
        pending = {**pending, "skipped_requests": skipped}
    # Humanize the card text before it is stored: the UI reads drafts back from the ledger.
    # Execution uses `params`, which keep the real IDs.
    pending = {
        **pending,
        "title": humanize_ids(str(pending.get("title") or ""), ctx),
        "summary": humanize_ids(str(pending.get("summary") or ""), ctx),
        "warnings": [humanize_ids(str(w), ctx) for w in pending.get("warnings") or []],
    }
    issued = copilot.issue_approval(customer_id=customer_id, conversation_id=conversation_id, pending=pending)
    if issued.get("superseded"):
        answer = (
            f"{answer}\n\n> **Note:** this draft replaces the previous pending action, which can no longer be approved."
        )
    return issued["pending_approval"], answer
