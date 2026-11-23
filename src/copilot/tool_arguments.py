"""Strict validation of model-supplied tool arguments (ARQ-002 P2-2).

One helper validates *every* tool call that can carry arguments produced by a remote model. It is
called before any tool stage/execute path, never after. A refusal is a typed value (not an exception
that could be swallowed) and carries a collector-facing message; no value is ever guessed or repaired.
The customer is always the server-resolved tenant: a ``customer_id`` argument is refused outright.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

from altpay.client import parse_utc_iso

if TYPE_CHECKING:
    from src.copilot.tools.base import ToolContext

# Tool name -> allowed argument keys. Read tools accept *no* arguments; their schemas are empty.
_ALLOWED: dict[str, frozenset[str]] = {
    "get_gold_customer_balance_and_invoices": frozenset(),
    "get_gold_oldest_overdue_invoice": frozenset(),
    "get_gold_bank_settlements": frozenset(),
    "get_customer_contacts_and_touch_history": frozenset(),
    "send_payment_link_reminder": frozenset({"invoice_ids", "channel", "note"}),
    "place_outbound_call": frozenset({"contact_id", "invoice_ids"}),
    "propose_payment_plan": frozenset({"invoice_ids", "num_instalments"}),
    "offer_autopay": frozenset({"contact_id"}),
    "set_reminder_schedule": frozenset({"schedule"}),
    "schedule_message": frozenset({"channel", "send_at_utc", "contact_id", "invoice_id", "note"}),
}
_REQUIRED_INVOICES = frozenset({"send_payment_link_reminder", "propose_payment_plan"})


@dataclass(frozen=True)
class ArgumentRefusal:
    """A typed, side-effect-free refusal of a model-supplied argument set."""

    reason: str
    message: str

    def __bool__(self) -> bool:
        return False


@dataclass(frozen=True)
class ValidatedArguments:
    """Normalised keyword arguments safe to pass to a tool's ``stage`` method."""

    tool: str
    values: dict[str, Any]

    def __bool__(self) -> bool:
        return True


ValidateResult = ValidatedArguments | ArgumentRefusal


def _refuse(reason: str, detail: str) -> ArgumentRefusal:
    return ArgumentRefusal(
        reason=reason,
        message=(
            f"I can't do that: {detail} I did not change anything or spend anything. "
            "Ask again using a customer, invoice and contact from the account that is open here."
        ),
    )


def _resolve_invoice(tctx: ToolContext, raw: Any) -> dict[str, Any] | None:
    if not isinstance(raw, str):
        return None
    needle = raw.strip().lower()
    if not needle:
        return None
    for inv in tctx.ctx.open_invoices:
        if needle in {str(inv["invoice_id"]).lower(), str(inv["number"]).lower(), str(inv["number"]).upper()}:
            return inv
    return None


def _resolve_contact(tctx: ToolContext, raw: Any) -> dict[str, Any] | None:
    if not isinstance(raw, str):
        return None
    needle = raw.strip().lower()
    if not needle:
        return None
    return next((c for c in tctx.ctx.contacts if str(c["contact_id"]).lower() == needle), None)


def validate_model_arguments(tctx: ToolContext, tool_name: str, args: Any) -> ValidateResult:
    """Validate and normalise model arguments, or return an ``ArgumentRefusal`` (never a guess)."""
    allowed = _ALLOWED.get(tool_name)
    if allowed is None:
        return _refuse("unknown_tool", f"The tool `{tool_name}` does not exist in this workspace.")
    if not isinstance(args, dict):
        return _refuse("not_an_object", f"The arguments for `{tool_name}` are not an object.")
    if "customer_id" in args:
        return _refuse(
            "tenant_override",
            "the customer is fixed by the open account and cannot be changed by a tool argument.",
        )
    unknown = sorted(str(k) for k in args if k not in allowed)
    if unknown:
        return _refuse("unknown_argument", f"Unknown argument(s) for `{tool_name}`: {', '.join(unknown)}.")

    values: dict[str, Any] = {}
    cust_name = tctx.ctx.customer_360["name"]

    # Invoices: every supplied id must be an *open* invoice of this customer. No silent dropping,
    # no fallback to resolve_target_invoices() when a model named an unknown or foreign invoice.
    single = "invoice_id" if "invoice_id" in allowed else None
    if single and single in args:
        inv = _resolve_invoice(tctx, args[single])
        if inv is None:
            return _refuse("unknown_invoice", f"that invoice is not an open invoice of **{cust_name}**.")
        values["target_invoices"] = [inv]
    elif "invoice_ids" in allowed:
        raw_ids = args.get("invoice_ids")
        if tool_name in _REQUIRED_INVOICES and (not isinstance(raw_ids, list) or not raw_ids):
            return _refuse("missing_invoice", f"`{tool_name}` needs at least one open invoice of **{cust_name}**.")
        if raw_ids is not None and not isinstance(raw_ids, list):
            return _refuse("bad_invoice_list", "`invoice_ids` must be a list of invoice identifiers.")
        resolved: list[dict[str, Any]] = []
        for raw in raw_ids or []:
            inv = _resolve_invoice(tctx, raw)
            if inv is None:
                return _refuse(
                    "unknown_invoice", f"one of the named invoices is not an open invoice of **{cust_name}**."
                )
            resolved.append(inv)
        if resolved:
            values["target_invoices"] = resolved
        elif tool_name in _REQUIRED_INVOICES:
            return _refuse("missing_invoice", f"`{tool_name}` needs at least one open invoice of **{cust_name}**.")

    if "contact_id" in allowed and "contact_id" in args:
        contact = _resolve_contact(tctx, args["contact_id"])
        if contact is None:
            return _refuse("unknown_contact", f"that contact is not on file for **{cust_name}**.")
        values["contact_id"] = contact["contact_id"]

    if "num_instalments" in args:
        raw_n = args["num_instalments"]
        n = raw_n if isinstance(raw_n, int) and not isinstance(raw_n, bool) else None
        if n is None and isinstance(raw_n, str) and raw_n.strip().isdigit():
            n = int(raw_n.strip())
        if n is None or not (2 <= n <= 6):
            return _refuse("bad_instalments", "instalments must be a whole number from 2 to 6.")
        values["num_instalments"] = n

    if "schedule" in args:
        schedule = args["schedule"]
        if not isinstance(schedule, str) or schedule.strip().lower() not in {"off", "gentle", "standard", "firm"}:
            return _refuse("bad_schedule", "the reminder schedule must be off, gentle, standard, or firm.")
        values["schedule"] = schedule.strip().lower()

    if "channel" in args:
        channels = {"auto", "email", "sms"} if tool_name == "send_payment_link_reminder" else {"email", "sms"}
        channel = args["channel"]
        if not isinstance(channel, str) or channel.strip().lower() not in channels:
            return _refuse("bad_channel", f"the channel must be one of: {', '.join(sorted(channels))}.")
        values["prefer_channel"] = channel.strip().lower()

    if "send_at_utc" in args:
        raw_date = args["send_at_utc"]
        try:
            send_at = parse_utc_iso(str(raw_date))
            now = parse_utc_iso(str(tctx.ctx.oltp_snapshot["current_utc"]))
        except (TypeError, ValueError):
            return _refuse("bad_date", "the send time must be a valid UTC date and time.")
        if send_at <= now:
            return _refuse("past_date", "the send time must be in the future (the virtual clock is authoritative).")
        values["send_at_utc"] = str(raw_date).strip()

    if "note" in args:
        if not isinstance(args["note"], str):
            return _refuse("bad_note", "the note must be text.")
        values["note"] = args["note"]

    return ValidatedArguments(tool=tool_name, values=values)
