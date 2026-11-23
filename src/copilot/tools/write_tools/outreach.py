"""Outreach drafts: a payment-link reminder (email, SMS or scheduled), an outbound call, a scheduled message."""

from __future__ import annotations

from datetime import timedelta
from typing import Any

from altpay.client import format_utc_iso, parse_utc_iso
from src.copilot.tools.base import StagedWriteTool, ToolContext, fmt_money, local_time_label
from src.copilot.tools.write_tools.drafts import (
    _idempotency_key,
    _collectible,
    _contact,
    _delivery_note,
    _draft,
    _fatigue_now,
    _fatigue_warnings,
    _freeze_invoices,
    _is_churned,
    _numbers,
    _still_open_targets,
    _touch_week_params,
    approve_hint,
)


class SendPaymentLinkReminderTool(StagedWriteTool):
    name = "send_payment_link_reminder"
    description = "Stage a free exact-cents Payment Link + compliant email/SMS/scheduled delivery for human approval."
    parameters = {
        "type": "object",
        "properties": {
            "invoice_ids": {"type": "array", "items": {"type": "string"}},
            "channel": {"type": "string", "enum": ["auto", "email", "sms"]},
            "note": {"type": "string"},
        },
        "required": ["invoice_ids"],
    }

    def stage(
        self,
        tctx: ToolContext,
        *,
        target_invoices: list[dict[str, Any]] | None = None,
        prefer_channel: str = "auto",
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        currency = ctx.customer_360["currency"]
        if _is_churned(tctx):
            return f"Cannot send outreach to **{cust_name}** because the customer has churned after 2 complaints.", None

        invs = _collectible(target_invoices if target_invoices is not None else tctx.resolve_target_invoices())
        if not invs:
            return (
                f"**{cust_name}** currently has **$0.00 {currency}** open, so no reminder or payment link is needed.",
                None,
            )
        frozen = _freeze_invoices(invs)
        total, inv_curr = frozen["amount_cents"], frozen["currency"]

        email_contact = tctx.pick_best_email_contact()
        sms_contact = tctx.pick_best_sms_contact()
        consented_sms = next(
            (c for c in ctx.contacts if c["sms_effective_consent"] and c.get("phone") and c.get("next_sms_window_utc")),
            None,
        )
        bounced = [c for c in ctx.contacts if c.get("email_bounced_at")]
        bounce_note = (
            " Skipping the bounced email of "
            + ", ".join(f"{c['name']} (bounced {c['email_bounced_at']})" for c in bounced)
            + "."
            if bounced
            else ""
        )

        if prefer_channel == "sms" and not consented_sms:
            suggestion = (
                f"I suggest **Email ($0.01)** to **{email_contact['name']}** ({email_contact['email']}) instead: "
                'ask "send them a reminder by email".'
                if email_contact
                else "There is no valid email on file either, so a call is the remaining channel."
            )
            return (
                f"No valid SMS channel for **{cust_name}**: no contact has active SMS consent, and AltPay refuses SMS "
                f"without consent. {suggestion}",
                None,
            )

        send_at: str | None = None
        if prefer_channel == "sms" and sms_contact:
            route, contact, cost_cents = "sms", sms_contact, 5
            route_desc = f"**SMS ($0.05)** to **{contact['name']}** ({contact['phone']}, {contact['local_time_label']} their time)"
        elif email_contact and prefer_channel in {"auto", "email"}:
            route, contact, cost_cents = "email", email_contact, 1
            route_desc = f"**Email ($0.01)** to **{contact['name']}** ({contact['email']})"
        elif sms_contact:
            route, contact, cost_cents = "sms", sms_contact, 5
            route_desc = f"**SMS ($0.05)** to **{contact['name']}** ({contact['phone']})"
        elif consented_sms:
            route, contact, cost_cents = "scheduled_sms", consented_sms, 5
            send_at = str(consented_sms["next_sms_window_utc"])
            route_desc = (
                f"**SMS scheduled for {local_time_label(send_at, contact['timezone'])}** (their time; $0.05 at send time) "
                f"to **{contact['name']}**, because their SMS window is closed now"
            )
        else:
            route, contact, cost_cents = "link_only", None, 0
            route_desc = "no channel ($0.00): there is no valid email or consented SMS contact on file, so the link is only created"

        warnings, fatigue_md = _fatigue_warnings(tctx, self.name, send_at) if contact else ([], "")
        summary = (
            f"Create free Payment Link ($0.00) for {fmt_money(total, inv_curr)} covering {_numbers(frozen)} "
            f"and deliver via {route_desc.replace('**', '')}."
        )
        pending = _draft(
            self.name,
            "Create Payment Link & Send Reminder",
            summary,
            cost_cents,
            ctx.canonical_customer_id,
            warnings,
            {
                **frozen,
                "prefer_channel": prefer_channel,
                "route": route,
                "contact_id": contact["contact_id"] if contact else None,
                "contact_name": contact["name"] if contact else None,
                "send_at_utc": send_at,
                "fatigue": _fatigue_now(tctx, send_at) if contact else None,
                **_touch_week_params(tctx, send_at),
            },
        )
        answer = (
            f"**Draft for your approval:** create a free exact-amount payment link ($0.00) for "
            f"**{fmt_money(total, inv_curr)}** covering {_numbers(frozen)} and deliver it via {route_desc}.{bounce_note}"
            f"{fatigue_md}\n\n{approve_hint('send', bool(fatigue_md))}"
        )
        return answer, pending

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        params = pending.get("params") or {}
        return {
            "target_invoices": _still_open_targets(tctx, params),
            "prefer_channel": str(params.get("prefer_channel") or "auto"),
        }

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        ctx = tctx.ctx
        cid = ctx.canonical_customer_id
        p = pending["params"]
        total, currency, inv_ids = int(p["amount_cents"]), str(p["currency"]), list(p["invoice_ids"])
        numbers = _numbers(p)
        route = p["route"]
        contact = _contact(tctx, p.get("contact_id"))
        idem_key = _idempotency_key(pending)

        body_text = (
            f"Hello, this is a friendly reminder from Quellbrook IT Services about invoice {numbers} "
            f"for {fmt_money(total, currency)}. You can pay securely online here: {{payment_link_url}}"
        )
        made = f"Created a free payment link for **{fmt_money(total, currency)}** covering {numbers}"
        delivery_tool = {"email": "send_email", "sms": "send_sms", "scheduled_sms": "schedule_message"}.get(route)
        if delivery_tool is None or contact is None:
            link_res = tctx.altpay.create_payment_link(
                customer_id=cid, invoice_ids=inv_ids, amount_cents=total, idempotency_key=idem_key
            )
            actions: list[dict[str, Any]] = [{"tool": "create_payment_link", "result": link_res}]
            sent = "but did not deliver it: there is no valid email or consented SMS contact on file"
            return f"{made}, {sent}.\n\nPayment link: {link_res['url']}", actions
        # Link + delivery in one AltPay transaction (ARCH-20): a refused send creates no link and never
        # supersedes a link the customer already has.
        res = tctx.altpay.deliver_payment_link(
            customer_id=cid,
            invoice_ids=inv_ids,
            amount_cents=total,
            channel=route,
            contact_id=contact["contact_id"],
            subject=f"Payment reminder: invoice {numbers} ({fmt_money(total, currency)})",
            body=body_text,
            send_at_utc=p.get("send_at_utc") if route == "scheduled_sms" else None,
            confirm_fatigue=p.get("fatigue"),
            idempotency_key=idem_key,
        )
        link_res, delivered = res["payment_link"], res["delivery"]
        link_url = link_res["url"]
        actions = [{"tool": "create_payment_link", "result": link_res}, {"tool": delivery_tool, "result": delivered}]
        if route == "email":
            sent = f"and emailed it to **{contact['name']}** ({contact['email']}, $0.01): {_delivery_note(delivered['touch'], delivered.get('customer_state'))}"
        elif route == "sms":
            sent = f"and texted it to **{contact['name']}** ({contact['phone']}, $0.05): {_delivery_note(delivered['touch'], delivered.get('customer_state'))}"
        else:
            sent = (
                f"and scheduled an SMS to **{contact['name']}** for "
                f"**{local_time_label(p['send_at_utc'], contact['timezone'])}** their time ($0.05, charged at send time)"
            )
        return f"{made}, {sent}.\n\nPayment link: {link_url}", actions


class PlaceOutboundCallTool(StagedWriteTool):
    name = "place_outbound_call"
    description = "Stage a $2.00 outbound call during Mon-Fri 09:00-17:00 contact local time for human approval."
    parameters = {
        "type": "object",
        "properties": {
            "contact_id": {"type": "string"},
            "invoice_ids": {"type": "array", "items": {"type": "string"}},
        },
    }

    def stage(
        self,
        tctx: ToolContext,
        *,
        target_invoices: list[dict[str, Any]] | None = None,
        contact_id: str | None = None,
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        warnings, fatigue_md = _fatigue_warnings(tctx, self.name)
        if _is_churned(tctx):
            return (
                f"Cannot place an outbound call ($2.00) for **{cust_name}** because the customer has churned after 2 complaints.",
                None,
            )

        invs = _collectible(target_invoices if target_invoices is not None else tctx.resolve_target_invoices())
        call_contact = tctx.pick_target_contact(contact_id=contact_id) if contact_id else None
        if not call_contact or not call_contact.get("call_available_now"):
            call_contact = tctx.pick_best_call_contact()
        if not call_contact:
            return self.closed_window_answer(tctx), None

        frozen = _freeze_invoices(invs)
        summary = f"Place $2.00 outbound call to {call_contact['name']} ({call_contact['phone']}, {call_contact['timezone']})."
        pending = _draft(
            self.name,
            "Place Outbound Call ($2.00)",
            summary,
            200,
            ctx.canonical_customer_id,
            warnings,
            {
                **frozen,
                "route": "call",
                "contact_id": call_contact["contact_id"],
                "contact_name": call_contact["name"],
                "fatigue": _fatigue_now(tctx),
            },
        )
        about = f" about {_numbers(frozen)}" if invs else ""
        answer = (
            f"**Draft for your approval:** place an **outbound call ($2.00)** to **{call_contact['name']}** "
            f"({call_contact['phone']}, {call_contact['local_time_label']} their time){about}.{fatigue_md}\n\n"
            f"{approve_hint('place the call', bool(fatigue_md))}"
        )
        return answer, pending

    @staticmethod
    def closed_window_answer(tctx: ToolContext) -> str:
        """Refuse a call outside every contact's window, with the next best action (like the SMS refusal)."""
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        phones = [c for c in ctx.contacts if c.get("phone") and c.get("next_call_window_utc")]
        if not phones:
            return f"Cannot place an outbound call ($2.00) for **{cust_name}**: no contact on file has a phone number and a known time zone."
        nxt = min(phones, key=lambda c: c["next_call_window_utc"])
        opens = local_time_label(nxt["next_call_window_utc"], nxt["timezone"])
        email = tctx.pick_best_email_contact()
        offer = (
            f' Meanwhile I can draft an **Email ($0.01)** to **{email["name"]}** now: ask "send them a reminder by email".'
            if email
            else ""
        )
        return (
            f"Cannot place an outbound call ($2.00) for **{cust_name}** right now: calls are allowed Mon-Fri "
            f"09:00-17:00 in the contact's local time, and it is {nxt['local_time_label']} for **{nxt['name']}**. "
            f"Their call window opens **{opens}** their time.{offer}"
        )

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        params = pending.get("params") or {}
        return {"target_invoices": _still_open_targets(tctx, params), "contact_id": params.get("contact_id")}

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        p = pending["params"]
        contact = _contact(tctx, p["contact_id"])
        assert contact is not None  # draft_stale_reasons refuses a vanished contact
        call_res = tctx.altpay.place_call(
            customer_id=tctx.ctx.canonical_customer_id,
            contact_id=contact["contact_id"],
            invoice_ids=list(p["invoice_ids"]),
            confirm_fatigue=p.get("fatigue"),
            idempotency_key=_idempotency_key(pending),
        )
        return (
            f"Called **{contact['name']}** ({contact['phone']}, $2.00): "
            f"{_delivery_note(call_res['touch'], call_res.get('customer_state'))}.",
            [{"tool": self.name, "result": call_res}],
        )


class ScheduleMessageTool(StagedWriteTool):
    name = "schedule_message"
    description = (
        "Stage a scheduled email ($0.01 at send time) or consented SMS ($0.05 at send time) for human approval."
    )
    parameters = {
        "type": "object",
        "properties": {
            "channel": {"type": "string", "enum": ["email", "sms"]},
            "send_at_utc": {"type": "string"},
            "contact_id": {"type": "string"},
            "invoice_id": {"type": "string"},
            "note": {"type": "string"},
        },
        "required": ["channel", "send_at_utc"],
    }

    def stage(
        self,
        tctx: ToolContext,
        *,
        target_invoices: list[dict[str, Any]] | None = None,
        prefer_channel: str = "email",
        contact_id: str | None = None,
        send_at_utc: str | None = None,
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        if _is_churned(tctx):
            return (
                f"Cannot schedule a message for **{cust_name}** because the customer has churned after 2 complaints.",
                None,
            )

        chan = (prefer_channel if prefer_channel in {"email", "sms"} else "email").lower()
        if chan == "sms":
            contact = (
                tctx.pick_target_contact(contact_id=contact_id)
                if contact_id
                else next((c for c in ctx.contacts if c["sms_effective_consent"] and c.get("phone")), None)
            )
            if not contact or not contact["sms_effective_consent"] or not contact.get("phone"):
                return (
                    f"Cannot schedule an **SMS** ($0.05) for **{cust_name}**: no contact on file has active SMS consent and a phone number.",
                    None,
                )
            cost_cents = 5
            target_utc = send_at_utc or contact.get("next_sms_window_utc")
            if not target_utc:
                return (
                    f"Cannot schedule an **SMS** for **{cust_name}**: {contact['name']}'s time zone is unknown, "
                    "so the SMS window cannot be checked. Email is still possible.",
                    None,
                )
        else:
            contact = tctx.pick_target_contact(contact_id=contact_id) if contact_id else tctx.pick_best_email_contact()
            if not contact or not contact.get("email_valid"):
                return (
                    f"Cannot schedule an **Email** ($0.01) for **{cust_name}**: no valid email contact is available.",
                    None,
                )
            cost_cents = 1
            now_dt = parse_utc_iso(ctx.oltp_snapshot["current_utc"])
            target_utc = send_at_utc or format_utc_iso(now_dt + timedelta(hours=1))

        invs = _collectible(target_invoices if target_invoices is not None else tctx.resolve_target_invoices())
        frozen = _freeze_invoices(invs)
        when = local_time_label(target_utc, contact["timezone"])
        warnings, fatigue_md = _fatigue_warnings(tctx, self.name, target_utc)
        summary = f"Schedule {chan.upper()} ({fmt_money(cost_cents, '')} at send time) to {contact['name']} for {when} their time."
        pending = _draft(
            self.name,
            f"Schedule {chan.upper()} ({fmt_money(cost_cents, '')} at send)",
            summary,
            cost_cents,
            ctx.canonical_customer_id,
            warnings,
            {
                **frozen,
                "channel": chan,
                "route": "scheduled_sms" if chan == "sms" else "email",
                "send_at_utc": target_utc,
                "contact_id": contact["contact_id"],
                "contact_name": contact["name"],
                "fatigue": _fatigue_now(tctx, target_utc),
                **_touch_week_params(tctx, target_utc),
            },
        )
        covering = (
            f" with a payment link for **{fmt_money(frozen['amount_cents'], frozen['currency'])}** ({_numbers(frozen)})"
            if invs
            else ""
        )
        answer = (
            f"**Draft for your approval:** schedule an **{chan.upper()}** ({fmt_money(cost_cents, '')}, charged at send time) "
            f"to **{contact['name']}** for **{when}** their time{covering}.{fatigue_md}\n\n"
            f"{approve_hint('schedule it', bool(fatigue_md))}"
        )
        return answer, pending

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        params = pending.get("params") or {}
        send_at = params.get("send_at_utc")
        now = parse_utc_iso(tctx.ctx.oltp_snapshot["current_utc"])
        return {
            "target_invoices": _still_open_targets(tctx, params),
            "prefer_channel": params.get("channel") or "email",
            "contact_id": params.get("contact_id"),
            "send_at_utc": send_at if send_at and parse_utc_iso(str(send_at)) > now else None,
        }

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        ctx = tctx.ctx
        cid = ctx.canonical_customer_id
        p = pending["params"]
        chan = str(p["channel"])
        contact = _contact(tctx, p["contact_id"])
        assert contact is not None  # draft_stale_reasons refuses a vanished contact
        idem_key = _idempotency_key(pending)

        actions: list[dict[str, Any]] = []
        if p.get("invoice_ids"):
            # Link + scheduled message in one AltPay transaction (ARCH-20).
            res = tctx.altpay.deliver_payment_link(
                customer_id=cid,
                invoice_ids=list(p["invoice_ids"]),
                amount_cents=int(p["amount_cents"]),
                channel=f"scheduled_{chan}",
                contact_id=contact["contact_id"],
                body=(
                    f"Reminder from Quellbrook IT Services about invoice {_numbers(p)} for "
                    f"{fmt_money(int(p['amount_cents']), str(p['currency']))}. Pay securely online: {{payment_link_url}}"
                ),
                send_at_utc=p["send_at_utc"],
                confirm_fatigue=p.get("fatigue"),
                idempotency_key=idem_key,
            )
            actions.append({"tool": "create_payment_link", "result": res["payment_link"]})
            sched_res = res["delivery"]
        else:
            sched_res = tctx.altpay.schedule_message(
                customer_id=cid,
                contact_id=contact["contact_id"],
                channel=chan,
                body="Scheduled account follow-up from Quellbrook IT Services.",
                send_at_utc=p["send_at_utc"],
                confirm_fatigue=p.get("fatigue"),
                idempotency_key=idem_key,
            )
        actions.append({"tool": "schedule_message", "result": sched_res})
        sched = sched_res["scheduled_message"]
        cost_label = "$0.05" if chan == "sms" else "$0.01"
        answer = (
            f"Scheduled an **{chan.upper()}** to **{contact['name']}** for "
            f"**{local_time_label(sched['send_at_utc'], contact['timezone'])}** their time. "
            f"AltPay charges {cost_label} and checks the channel rules **at send time**."
        )
        return answer, actions
