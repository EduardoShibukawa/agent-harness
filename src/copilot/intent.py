"""Draft helpers shared by the handlers and the draft card (no message parsing: that is `routing/`)."""

from __future__ import annotations

from typing import Any

from src.copilot.routing.step0 import approval_decision as is_approval_confirmation
from src.copilot.routing.step0 import draft_families, is_hedged, is_typed_send

__all__ = [
    "draft_channel_label",
    "draft_decision_hint",
    "draft_families",
    "is_approval_confirmation",
    "is_hedged",
    "is_typed_send",
    "requires_typed_send",
]


def requires_typed_send(pending: dict[str, Any] | None) -> bool:
    """A draft whose frozen outcome is a certain complaint or churn needs the typed SEND, not 'Approve'."""
    if not pending:
        return False
    fatigue = (pending.get("params") or {}).get("fatigue")
    return bool(pending.get("requires_typed_confirmation")) or fatigue in {"complaint", "churn"}


def draft_channel_label(pending: dict[str, Any]) -> str:
    """'an email', 'an SMS', 'a call', … : what the draft will actually send."""
    fams = draft_families(pending)
    for family, label in (
        ("call", "a call"),
        ("sms", "an SMS"),
        ("email", "an email"),
        ("plan", "a payment plan"),
        ("autopay", "an Auto-Pay offer"),
        ("reminder", "a reminder-schedule change"),
    ):
        if family in fams:
            return label
    return "an action"


def draft_decision_hint(pending: dict[str, Any] | None) -> str:
    """How to decide the open draft, in every answer that mentions it (JUDGE-A-27)."""
    if requires_typed_send(pending):
        churn = ((pending or {}).get("params") or {}).get("fatigue") == "churn"
        outcome = "churn the customer" if churn else "cause a complaint"
        return f"type **SEND** to run it (it will {outcome}; **Approve** is not enough), or **Reject** to cancel it"
    return "reply **Approve** to run it, or **Reject** to cancel it"
