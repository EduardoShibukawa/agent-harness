"""Offer drafts: a payment plan, an Auto-Pay offer, a built-in reminder schedule change."""

from __future__ import annotations

from datetime import date, timedelta
from typing import Any

from src.copilot.tools.base import StagedWriteTool, ToolContext, fmt_money
from src.copilot.tools.write_tools.drafts import (
    APPROVE_HINT,
    AUTOPAY_URL,
    PLAN_URL,
    _collectible,
    _contact,
    _deliver_offer_by_email,
    _draft,
    _fatigue_now,
    _fatigue_warnings,
    _freeze_invoices,
    _idempotency_key,
    _is_churned,
    _numbers,
    _partial_on_refusal,
    _still_open_targets,
    approve_hint,
)


class ProposePaymentPlanTool(StagedWriteTool):
    name = "propose_payment_plan"
    description = "Stage a free Payment Plan (2 to 6 instalments, each >= 200.00 in invoice currency, exact outstanding) for human approval."
    parameters = {
        "type": "object",
        "properties": {
            "invoice_ids": {"type": "array", "items": {"type": "string"}},
            "num_instalments": {"type": "integer", "minimum": 2, "maximum": 6},
        },
        "required": ["invoice_ids"],
    }

    def stage(
        self,
        tctx: ToolContext,
        *,
        target_invoices: list[dict[str, Any]] | None = None,
        num_instalments: int | None = None,
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        if _is_churned(tctx):
            return (
                f"Cannot propose a Payment Plan to **{cust_name}** because the customer has churned after 2 complaints.",
                None,
            )

        invs = _collectible(target_invoices if target_invoices is not None else tctx.resolve_target_invoices())
        if not invs:
            return (
                f"**{cust_name}** currently has **$0.00 {ctx.customer_360['currency']}** open, so no Payment Plan is needed.",
                None,
            )
        frozen = _freeze_invoices(invs)
        total, inv_curr = frozen["amount_cents"], frozen["currency"]

        requested_n = num_instalments if num_instalments is not None else tctx.extract_num_instalments()
        if requested_n is not None:
            if not (2 <= requested_n <= 6):
                return (
                    f"Cannot create a **{requested_n}-instalment** Payment Plan: per AltPay policy (`CON-002`), "
                    "a Payment Plan must have between **2 and 6 instalments**, each at least **`200.00`** in the invoice currency.",
                    None,
                )
            n = requested_n
        else:
            n = min(3, max(2, total // 20000))

        if total < 20000 * n:
            return (
                f"Cannot create a **{n}-instalment** Payment Plan for {_numbers(frozen)} (**{fmt_money(total, inv_curr)}**): "
                f"per AltPay policy (`CON-002`), each instalment must be at least **`200.00 {inv_curr}`** "
                f"(minimum **{fmt_money(20000 * n, inv_curr)}** total for {n} instalments).",
                None,
            )

        today_date = date.fromisoformat(ctx.oltp_snapshot["current_utc"][:10])
        base_cents, rem_cents = divmod(total, n)
        instalments = [
            {
                "due_date": (today_date + timedelta(days=14 * idx)).isoformat(),
                "amount_cents": base_cents + (1 if idx < rem_cents else 0),
            }
            for idx in range(n)
        ]
        preview_lines = "\n".join(
            f"- Instalment {idx + 1} ({inst['due_date']}): **{fmt_money(inst['amount_cents'], inv_curr)}**"
            for idx, inst in enumerate(instalments)
        )
        email_contact = tctx.pick_best_email_contact()
        cost_cents = 1 if email_contact else 0
        delivery = (
            f"deliver it by **Email ($0.01)** to **{email_contact['name']}**"
            if email_contact
            else "create it only (no valid email on file, so it is **not delivered** yet)"
        )
        summary = (
            f"Propose free {n}-instalment Payment Plan for {fmt_money(total, inv_curr)} covering "
            f"{_numbers(frozen)} and {delivery.replace('**', '')}."
        )
        warnings, fatigue_md = _fatigue_warnings(tctx, self.name) if email_contact else ([], "")
        pending = _draft(
            self.name,
            f"Propose {n}-Instalment Payment Plan",
            summary,
            cost_cents,
            ctx.canonical_customer_id,
            warnings,
            {
                **frozen,
                "num_instalments": n,
                "instalments": instalments,
                "route": "email" if email_contact else "none",
                "contact_id": email_contact["contact_id"] if email_contact else None,
                "contact_name": email_contact["name"] if email_contact else None,
                "fatigue": _fatigue_now(tctx) if email_contact else None,
            },
        )
        answer = (
            f"**Draft for your approval:** propose a free **{n}-instalment Payment Plan ($0.00)** to **{cust_name}** "
            f"covering {_numbers(frozen)} (**{fmt_money(total, inv_curr)}** exact):\n{preview_lines}\n\n"
            f"On approval I will create it and {delivery}; the customer answers only once it is delivered.{fatigue_md}\n\n"
            f"{approve_hint('propose this plan', bool(fatigue_md))}"
        )
        return answer, pending

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        params = pending.get("params") or {}
        return {"target_invoices": _still_open_targets(tctx, params), "num_instalments": params.get("num_instalments")}

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        ctx = tctx.ctx
        p = pending["params"]
        idem_key = _idempotency_key(pending)
        currency, total, n = str(p["currency"]), int(p["amount_cents"]), int(p["num_instalments"])
        plan_res = tctx.altpay.create_payment_plan(
            customer_id=ctx.canonical_customer_id,
            invoice_ids=list(p["invoice_ids"]),
            instalments=list(p["instalments"]),
            idempotency_key=idem_key,
        )
        schedule_lines = "\n".join(
            f"- Instalment {idx + 1} ({inst['due_date']}): **{fmt_money(inst['amount_cents'], currency)}**"
            for idx, inst in enumerate(plan_res["instalments"])
        )
        actions: list[dict[str, Any]] = [{"tool": self.name, "result": plan_res}]
        plan_url = PLAN_URL.format(plan_id=plan_res["plan_id"])
        send_res, delivery_note = _partial_on_refusal(
            actions,
            lambda: _deliver_offer_by_email(
                tctx,
                _contact(tctx, p.get("contact_id")),
                f"Payment plan proposal for invoice {_numbers(p)}",
                f"We can split {fmt_money(total, currency)} into {n} instalments:\n{schedule_lines}\n\n"
                f"Review and accept the plan here: {plan_url}",
                p.get("fatigue"),
                idempotency_key=idem_key,
            ),
        )
        if send_res is not None:
            actions.append({"tool": "send_email", "result": send_res})
        answer = (
            f"Created a free **{n}-instalment Payment Plan** for **{ctx.customer_360['name']}** covering {_numbers(p)} "
            f"(exact total **{fmt_money(total, currency)}**):\n{schedule_lines}\n\n{delivery_note.strip()}"
        )
        return answer, actions


class OfferAutopayTool(StagedWriteTool):
    name = "offer_autopay"
    description = "Stage a free Auto-Pay enrollment offer (future invoices only) for human approval."
    parameters = {
        "type": "object",
        "properties": {"contact_id": {"type": "string"}},
    }

    def stage(
        self,
        tctx: ToolContext,
        *,
        contact_id: str | None = None,
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        if _is_churned(tctx):
            return (
                f"Cannot offer Auto-Pay to **{cust_name}** because the customer has churned after 2 complaints.",
                None,
            )

        contact = tctx.pick_target_contact(contact_id=contact_id)
        if not contact:
            return f"Cannot offer Auto-Pay for **{cust_name}**: no contacts on file.", None

        deliverable = bool(contact.get("email_valid"))
        cost_cents = 1 if deliverable else 0
        warnings, _warn_md = _fatigue_warnings(tctx, self.name) if deliverable else ([], "")
        summary = f"Offer free Auto-Pay enrollment to {contact['name']} for future invoices" + (
            ", delivered by email ($0.01)." if deliverable else "; not deliverable by email (bounced or missing)."
        )
        pending = _draft(
            self.name,
            "Offer Auto-Pay Enrollment",
            summary,
            cost_cents,
            ctx.canonical_customer_id,
            warnings,
            {
                "contact_id": contact["contact_id"],
                "contact_name": contact["name"],
                "route": "email" if deliverable else "none",
                "fatigue": _fatigue_now(tctx) if deliverable else None,
            },
        )
        answer = (
            f"**Draft for your approval:** offer free **Auto-Pay enrollment ($0.00)** to **{contact['name']}**. "
            "Applies only to invoices issued after acceptance. "
            + (
                "It will be delivered by **Email ($0.01)**; the customer answers only once it is delivered."
                if deliverable
                else "This contact has no valid email, so the offer would stay offered (not delivered)."
            )
            + f"\n\n{approve_hint('send this offer', bool(warnings))}"
        )
        return answer, pending

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        return {"contact_id": (pending.get("params") or {}).get("contact_id")}

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        ctx = tctx.ctx
        p = pending["params"]
        contact = _contact(tctx, p["contact_id"])
        if contact is None:
            return (
                f"Cannot offer Auto-Pay for **{ctx.customer_360['name']}**: {p.get('contact_name')} is no longer on file.",
                [],
            )
        idem_key = _idempotency_key(pending)
        res = tctx.altpay.offer_autopay(
            customer_id=ctx.canonical_customer_id, contact_id=contact["contact_id"], idempotency_key=idem_key
        )
        actions: list[dict[str, Any]] = [{"tool": self.name, "result": res}]
        send_res, delivery_note = (
            _partial_on_refusal(
                actions,
                lambda: _deliver_offer_by_email(
                    tctx,
                    contact,
                    "Enroll in Auto-Pay for future Quellbrook invoices",
                    "Enroll in Auto-Pay so future Quellbrook IT Services invoices are paid automatically: "
                    + AUTOPAY_URL.format(offer_id=res["offer_id"]),
                    p.get("fatigue"),
                    idempotency_key=idem_key,
                ),
            )
            if p.get("route") == "email"
            else (None, " It was **not delivered**: this contact has no valid email.")
        )
        if send_res is not None:
            actions.append({"tool": "send_email", "result": send_res})
        answer = (
            f"Recorded a free Auto-Pay offer for **{ctx.customer_360['name']}** to **{contact['name']}**.{delivery_note} "
            "Note: Auto-Pay applies **only to invoices issued after acceptance** "
            "and does not retroactively pay already-open invoices."
        )
        return answer, actions


class SetReminderScheduleTool(StagedWriteTool):
    name = "set_reminder_schedule"
    description = "Stage a free built-in invoice reminder schedule change ('off', 'gentle', 'standard', or 'firm') for human approval."
    parameters = {
        "type": "object",
        "properties": {"schedule": {"type": "string", "enum": ["off", "gentle", "standard", "firm"]}},
        "required": ["schedule"],
    }
    outreach = False

    def stage(
        self,
        tctx: ToolContext,
        *,
        schedule: str | None = None,
        **_: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        warnings, _warn_md = _fatigue_warnings(tctx, self.name)
        sched = (schedule or "standard").strip().lower()
        if sched not in {"off", "gentle", "standard", "firm"}:
            return f"Invalid reminder schedule '{sched}'. Allowed: off, gentle, standard, firm.", None

        pending = _draft(
            self.name,
            f"Update Built-in Reminder Schedule -> {sched} ($0.00)",
            f"Change the built-in reminder email schedule to '{sched}' ($0.00).",
            0,
            ctx.canonical_customer_id,
            warnings,
            {"schedule": sched},
        )
        answer = (
            f"**Draft for your approval:** change **{cust_name}**'s built-in reminder email schedule ($0.00) to "
            f"**{sched}**.\n\n{APPROVE_HINT.format(verb='apply')}"
        )
        return answer, pending

    def restage_kwargs(self, tctx: ToolContext, pending: dict[str, Any]) -> dict[str, Any]:
        return {"schedule": (pending.get("params") or {}).get("schedule")}

    def execute_approved(self, tctx: ToolContext, pending: dict[str, Any]) -> tuple[str, list[dict[str, Any]]]:
        ctx = tctx.ctx
        sched = str(pending["params"]["schedule"])
        res = tctx.altpay.set_reminder_schedule(
            customer_id=ctx.canonical_customer_id, schedule=sched, idempotency_key=_idempotency_key(pending)
        )
        descriptions = {
            "off": "**off** (no automatic reminders)",
            "gentle": "**gentle** (one email 7 days after the due date)",
            "standard": "**standard** (one email 3 days before the due date, one on the due date, then every 7 days while overdue)",
            "firm": "**firm** (one email 3 days before the due date, one on the due date, then every 3 days while overdue)",
        }
        answer = (
            f"Updated the built-in reminder email schedule ($0.00) for **{ctx.customer_360['name']}** to {descriptions[sched]}. "
            "AltPay sends these emails automatically to the customer's primary contact."
        )
        return answer, [{"tool": self.name, "result": res}]
