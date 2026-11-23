"""Tenant-scoped Read and HITL Staged Write Tool contracts for the Collections Copilot."""

from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from typing import TYPE_CHECKING, Any
from zoneinfo import ZoneInfo, ZoneInfoNotFoundError

from altpay.client import AltPayClient, parse_utc_iso
from common.money import fmt_money as fmt_money
from src.knowledge.retriever import HybridContext

if TYPE_CHECKING:
    from src.copilot.routing.frame import Frame


# Plain names for touch mechanisms, shared by answers and charts (never the enum value).
MECHANISM_LABELS = {
    "email": "Email",
    "sms": "SMS",
    "outbound_call": "Call",
    "invoice_reminder": "Built-in reminder email",
}


def mechanism_label(mechanism: str) -> str:
    return MECHANISM_LABELS.get(str(mechanism), str(mechanism).replace("_", " ").capitalize())


def local_time_label(utc_iso: str, tz_name: str | None) -> str:
    """'2031-03-31T15:05:00Z' + 'America/Denver' -> 'Mon 31 Mar 09:05 MDT' (UTC when the zone is unknown)."""
    try:
        dt = parse_utc_iso(utc_iso)
    except (TypeError, ValueError):
        return str(utc_iso)
    try:
        dt = dt.astimezone(ZoneInfo(tz_name or "UTC"))
    except (ZoneInfoNotFoundError, ValueError):
        dt = dt.astimezone(ZoneInfo("UTC"))
    return dt.strftime("%a %d %b %H:%M %Z")


_TOUCH_STATUS = {
    "delivered": "delivered",
    "answered": "answered",
    "voicemail": "went to voicemail",
    "no_answer": "not answered",
    "bounced": "bounced (stale address), so it was not delivered",
    "failed": "failed",
}
_TOUCH_OUTCOME = {
    "ignored": "no reply yet",
    "none": "no reply yet",
    "replied": "the customer replied",
    "promise_to_pay": "the customer promised to pay",
    "paid": "the customer paid through the link",
    "paid_on_call": "the customer paid on the call",
    "dispute": "the customer disputed the invoice",
    "refused": "the customer refused to pay",
    "complaint": "the customer complained (SMS consent revoked)",
}


def touch_phrase(status: str, outcome: str, *, final: bool = False) -> str:
    """Plain words for a touch result: ('delivered', 'ignored') -> 'delivered, no reply yet'.

    `final=True` is for old touches, where "no reply yet" has become "no reply"."""
    status = str(status or "")
    outcome = str(outcome or "")
    if status in {"bounced", "voicemail", "no_answer", "failed"}:
        return _TOUCH_STATUS[status]
    said = _TOUCH_OUTCOME.get(outcome, outcome.replace("_", " ") or "no reply yet")
    if final and outcome in {"ignored", "none"}:
        said = "no reply"
    return f"{_TOUCH_STATUS.get(status, status.replace('_', ' '))}, {said}" if status else said


@dataclass
class ToolContext:
    """Immutable tenant-locked runtime context passed to every Copilot Read and Write tool.

    It carries the turn's `Frame` (routing/frame.py), never the raw message: tools read slots (invoices, contact,
    instalments, period), so no tool re-interprets the collector's words."""

    ctx: HybridContext
    altpay: AltPayClient
    frame: "Frame | None" = None
    history: list[dict[str, Any]] = field(default_factory=list)

    @property
    def canonical_customer_id(self) -> str:
        return self.ctx.canonical_customer_id

    @property
    def customer_360(self) -> dict[str, Any]:
        return self.ctx.customer_360

    def pick_best_email_contact(self) -> dict[str, Any] | None:
        valid = [c for c in self.ctx.contacts if c["email_valid"]]
        if not valid:
            return None
        primary = next((c for c in valid if c["role"] == "primary"), None)
        return primary or valid[0]

    def pick_best_sms_contact(self) -> dict[str, Any] | None:
        valid = [c for c in self.ctx.contacts if c["sms_available_now"]]
        if not valid:
            return None
        primary = next((c for c in valid if c["role"] == "primary"), None)
        return primary or valid[0]

    def pick_best_call_contact(self) -> dict[str, Any] | None:
        valid = [c for c in self.ctx.contacts if c["call_available_now"]]
        if not valid:
            return None
        primary = next((c for c in valid if c["role"] == "primary"), None)
        return primary or valid[0]

    def pick_target_contact(self, contact_id: str | None = None) -> dict[str, Any] | None:
        """The contact the tool names, else the one the collector named (Frame slot), else the primary."""
        if not self.ctx.contacts:
            return None
        named = contact_id or (self.frame.slots.contact if self.frame is not None else None)
        if named:
            target = named.strip().lower()
            matched = next((c for c in self.ctx.contacts if c["contact_id"] == target), None)
            if matched:
                return matched
        primary = next((c for c in self.ctx.contacts if c["role"] == "primary"), None)
        return primary or self.ctx.contacts[0]

    def resolve_target_invoices(self) -> list[dict[str, Any]]:
        """The invoices the Frame's InvoiceRef names, against this customer's open invoices.

        ids > all open/overdue > oldest > the previous turn's invoice ("that one", "it", "essa") > the oldest
        overdue invoice. Token-level slots, so "with" or "switch" never mean "it" (ARCH-47)."""
        open_invs = self.ctx.open_invoices
        if not open_invs:
            return []
        frame = self.frame
        ref = frame.slots.invoices if frame is not None else None
        kind = ref.kind if ref is not None else "default"
        oldest = self.ctx.oldest_overdue_invoice
        if kind == "ids" and ref is not None:
            wanted = {i.lower() for i in ref.ids}
            named = [inv for inv in open_invs if inv["number"].lower() in wanted or inv["invoice_id"].lower() in wanted]
            if named:
                return named
        elif kind == "all_open":
            return list(open_invs)
        elif kind == "all_overdue":
            return list(self.ctx.overdue_invoices or open_invs)
        elif kind == "previous" and frame is not None:
            previous = [inv for inv in open_invs if inv["number"] in frame.previous_invoices]
            if previous:
                return previous[:1]
        if oldest:
            return [oldest]
        return [open_invs[0]]

    def extract_num_instalments(self) -> int | None:
        return self.frame.slots.instalments if self.frame is not None else None


class ReadTool(ABC):
    """Auto-executed read-only Gold/OLTP tool."""

    name: str
    description: str
    parameters: dict[str, Any] = {"type": "object", "properties": {}}

    def schema(self) -> dict[str, Any]:
        return {
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            },
        }

    @abstractmethod
    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        """Return structured authoritative facts for the scoped customer."""

    @abstractmethod
    def format_answer(self, tctx: ToolContext) -> str:
        """Render a deterministic zero-math answer for the collector."""


class StagedWriteTool(ABC):
    """Mutating AltPay tool enforced behind two-phase Human-in-the-Loop (HITL) approval."""

    name: str
    description: str
    parameters: dict[str, Any]
    # Outreach tools are blocked once the customer churns; a reminder-schedule change is not outreach.
    outreach: bool = True

    def stale_reasons(self, tctx: ToolContext, pending: dict[str, Any]) -> list[str]:
        """Why the approved draft can no longer run exactly as the card showed it (empty = run it)."""
        from src.copilot.tools.write_tools import draft_stale_reasons

        return draft_stale_reasons(tctx, pending, outreach=self.outreach)

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        """`stage()` arguments for a fresh draft that replaces an out-of-date one."""
        return {}

    def schema(self) -> dict[str, Any]:
        return {
            "type": "function",
            "function": {
                "name": self.name,
                "description": self.description,
                "parameters": self.parameters,
            },
        }

    @abstractmethod
    def stage(self, tctx: ToolContext, **kwargs: Any) -> tuple[str, dict[str, Any] | None]:
        """Validate rules and prepare a pending_approval payload without mutating AltPay state."""

    @abstractmethod
    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        """Execute an approved pending_approval draft via AltPayClient."""
