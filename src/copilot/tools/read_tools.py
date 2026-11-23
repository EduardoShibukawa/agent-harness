"""Authoritative zero-math Gold & OLTP Read Tools for the Collections Copilot."""

from __future__ import annotations

from datetime import date, timedelta
from typing import Any

from src.copilot.routing.slots import PeriodSpec
from src.copilot.tools.base import ReadTool, ToolContext, fmt_money, mechanism_label, touch_phrase


# A read answer names at most this many invoices in prose (the most overdue first); the rest are counted
# and listed in a bounded `table` block (ARCH-31), so a large account degrades instead of failing.
PROSE_INVOICE_LIMIT = 25
TABLE_ROW_LIMIT = 100


def prose_invoices(invoices: list[dict[str, Any]]) -> tuple[list[dict[str, Any]], int]:
    """(the invoices to name in prose, how many more there are). Unchanged order when they all fit."""
    if len(invoices) <= PROSE_INVOICE_LIMIT:
        return list(invoices), 0
    ranked = sorted(invoices, key=lambda i: (-int(i.get("days_past_due") or 0), str(i.get("due_date") or "")))
    return ranked[:PROSE_INVOICE_LIMIT], len(invoices) - PROSE_INVOICE_LIMIT


def open_invoices_table(ctx: Any) -> dict[str, Any] | None:
    """A `table/1` payload of the open invoices (most overdue first, at most TABLE_ROW_LIMIT rows), only
    when the prose had to leave some out; None otherwise."""
    invoices = list(ctx.open_invoices)
    if len(invoices) <= PROSE_INVOICE_LIMIT:
        return None
    currency = ctx.customer_360["currency"]
    ranked = sorted(invoices, key=lambda i: (-int(i.get("days_past_due") or 0), str(i.get("due_date") or "")))
    shown = ranked[:TABLE_ROW_LIMIT]
    title = (
        f"Open invoices ({len(invoices)})"
        if len(shown) == len(invoices)
        else f"Open invoices: the {len(shown)} most overdue of {len(invoices)}"
    )
    return {
        "title": title,
        "columns": [
            {"key": "number", "label": "Invoice", "kind": "text", "align": "left"},
            {"key": "due_date", "label": "Due", "kind": "date", "align": "left"},
            {"key": "status", "label": "Status", "kind": "text", "align": "left"},
            {"key": "amount", "label": "Outstanding", "kind": "money", "align": "right"},
        ],
        "rows": [
            {
                "number": str(i["number"]),
                "due_date": str(i["due_date"])[:10],
                "status": f"{i['days_past_due']} days overdue" if i["effective_is_overdue"] else "not yet due",
                "amount": int(i["effective_outstanding_cents"]),
                "amount_label": fmt_money(i["effective_outstanding_cents"], currency),
            }
            for i in shown
        ],
    }


class GetGoldCustomerBalanceAndInvoicesTool(ReadTool):
    name = "get_gold_customer_balance_and_invoices"
    description = "Read exact pre-computed outstanding, overdue, and open invoice balances from the Gold layer."

    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        ctx = tctx.ctx
        curr = ctx.customer_360["currency"]
        return {
            "customer_id": ctx.canonical_customer_id,
            "customer_name": ctx.customer_360["name"],
            "currency": curr,
            "effective_outstanding_cents": ctx.effective_outstanding_cents,
            "effective_outstanding": fmt_money(ctx.effective_outstanding_cents, curr),
            "effective_overdue_cents": ctx.effective_overdue_cents,
            "effective_overdue": fmt_money(ctx.effective_overdue_cents, curr),
            "open_invoices": [
                {
                    "invoice_id": i["invoice_id"],
                    "number": i["number"],
                    "due_date": i["due_date"],
                    "days_past_due": i["days_past_due"],
                    "aging_bucket": i["aging_bucket"],
                    "effective_outstanding_cents": i["effective_outstanding_cents"],
                    "effective_outstanding": fmt_money(i["effective_outstanding_cents"], curr),
                    "is_overdue": i["effective_is_overdue"],
                }
                for i in ctx.open_invoices
            ],
        }

    def format_answer(self, tctx: ToolContext) -> str:
        ctx = tctx.ctx
        currency = ctx.customer_360["currency"]
        cust_name = ctx.customer_360["name"]
        named, more = prose_invoices(ctx.open_invoices)
        open_lines = [
            f"- **{inv['number']}**: **{fmt_money(inv['effective_outstanding_cents'], currency)}** "
            f"(due `{inv['due_date']}`, "
            + (
                f"**{inv['days_past_due']} days overdue**, {aging_label(inv['aging_bucket'])}"
                if inv["effective_is_overdue"]
                else "current, not yet due"
            )
            + ")"
            for inv in named
        ]
        if more:
            open_lines.append(f"- … and **{more} more** open invoice(s): see the table below (most overdue first).")
        breakdown = "\n".join(open_lines) if open_lines else "No open invoices."
        return (
            f"**{cust_name}** currently owes **{fmt_money(ctx.effective_outstanding_cents, currency)}** total "
            f"outstanding across {len(ctx.open_invoices)} open invoice(s), of which **{fmt_money(ctx.effective_overdue_cents, currency)}** "
            f"is **overdue** across {len(ctx.overdue_invoices)} invoice(s) as of `{ctx.as_of_date}`:\n{breakdown}"
        )


class GetGoldOldestOverdueInvoiceTool(ReadTool):
    name = "get_gold_oldest_overdue_invoice"
    description = "Read the single oldest overdue invoice and exact days_past_due from the Gold layer."

    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        ctx = tctx.ctx
        curr = ctx.customer_360["currency"]
        oldest = ctx.oldest_overdue_invoice
        return {
            "customer_id": ctx.canonical_customer_id,
            "oldest_overdue_invoice": (
                {
                    "invoice_id": oldest["invoice_id"],
                    "number": oldest["number"],
                    "due_date": oldest["due_date"],
                    "days_past_due": oldest["days_past_due"],
                    "aging_bucket": oldest["aging_bucket"],
                    "effective_outstanding_cents": oldest["effective_outstanding_cents"],
                    "effective_outstanding": fmt_money(oldest["effective_outstanding_cents"], curr),
                }
                if oldest
                else None
            ),
        }

    def format_answer(self, tctx: ToolContext) -> str:
        ctx = tctx.ctx
        currency = ctx.customer_360["currency"]
        cust_name = ctx.customer_360["name"]
        oldest = ctx.oldest_overdue_invoice
        if not oldest:
            return (
                f"**{cust_name}** currently has **no overdue invoices** "
                f"(total outstanding: **{fmt_money(ctx.effective_outstanding_cents, currency)}**)."
            )
        return (
            f"The oldest overdue invoice for **{cust_name}** is **{oldest['number']}**, "
            f"due **{oldest['due_date']}** (**{oldest['days_past_due']} days past due** as of `{ctx.as_of_date}`), "
            f"with an outstanding balance of **{fmt_money(oldest['effective_outstanding_cents'], currency)}**."
        )


DEFAULT_WINDOW_LABEL = "last 30 days"
WINDOW_HINT = (
    'To see another period, ask for a month ("February 2031"), "this calendar month", '
    '"previous calendar month", or a range ("from 2031-02-01 to 2031-02-28").'
)


def _month_bounds(year: int, month: int) -> tuple[date, date]:
    first = date(year, month, 1)
    nxt = date(year + (month == 12), month % 12 + 1, 1)
    return first, nxt - timedelta(days=1)


def window_from_period(spec: PeriodSpec, as_of_date: str) -> tuple[str, str, str]:
    """Return (start_date, end_date, label) for a settlement window, anchored to the report's as-of.

    The Frame's `period` slot names the window as written (explicit ISO ranges, named months en/pt with an optional
    year — without one, the most recent such month up to the as-of date —, "this/calendar month", "previous calendar
    month", 6/3/12-month windows; "last month" follows CON-001 = last 30 days). Anything else uses the last 30 days,
    and the answer says so (WINDOW_HINT).

    The money in Gold is a snapshot as of `meta.json`'s as_of date, so the window must not move when the virtual
    clock advances: otherwise payments on the boundary fall out of scope while balances and aging still report the
    as-of date (and the answer contradicts itself).
    """
    end_dt = date.fromisoformat(as_of_date[:10])
    if spec.kind == "range":
        a, b = sorted((date.fromisoformat(spec.start), date.fromisoformat(spec.end)))
        return a.isoformat(), b.isoformat(), f"{a.isoformat()} to {b.isoformat()}"
    if spec.kind == "prev_calendar":
        prev_last = end_dt.replace(day=1) - timedelta(days=1)
        a, b = _month_bounds(prev_last.year, prev_last.month)
        return a.isoformat(), b.isoformat(), f"calendar month {a.strftime('%B %Y')}"
    if spec.kind == "this_month":
        a, _ = _month_bounds(end_dt.year, end_dt.month)
        return a.isoformat(), end_dt.isoformat(), f"calendar month {a.strftime('%B %Y')} to date"
    if spec.kind == "month":
        year = spec.year or (end_dt.year if spec.month <= end_dt.month else end_dt.year - 1)
        a, b = _month_bounds(year, spec.month)
        b = min(b, end_dt) if a <= end_dt else b
        return a.isoformat(), b.isoformat(), f"calendar month {a.strftime('%B %Y')}"
    days, label = (spec.days, spec.label) if spec.kind == "days" else (30, DEFAULT_WINDOW_LABEL)
    start_dt = end_dt - timedelta(days=days - 1)
    return start_dt.isoformat(), end_dt.isoformat(), label


# Seeded pre-as-of touches: the export has no outreach log, so they are simulated (UX-18).
SIMULATED_TAG = " (simulated)"
_AGING_LABELS = {
    "1-30": "1-30 days late",
    "31-60": "31-60 days late",
    "61-90": "61-90 days late",
    "90+": "more than 90 days late",
}


def aging_label(bucket: str) -> str:
    return _AGING_LABELS.get(str(bucket), f"{bucket} days late")


RECENT_TOUCH_DAYS = 7
_RESPONSE_OUTCOMES = {
    "replied": "replied",
    "promise_to_pay": "promised to pay",
    "paid": "paid through a link",
    "paid_on_call": "paid on a call",
    "dispute": "disputed an invoice",
    "refused": "refused to pay",
    "complaint": "complained",
}


def touch_synthesis(ctx: Any, touches: list[dict[str, Any]]) -> str:
    """One line that answers "did they respond?" before the list."""
    names = {c["contact_id"]: c["name"] for c in ctx.contacts}
    last = max(touches, key=lambda t: t["occurred_at_utc"])
    last_what = mechanism_label(last["mechanism"]).lower()
    last_who = names.get(last.get("contact_id") or "", "the customer")
    last_note = f"the last one was {'an' if last_what[0] in 'aeiou' else 'a'} {last_what} to {last_who} on {last['occurred_at_utc'][:10]}"
    responses = [t for t in touches if t["outcome"] in _RESPONSE_OUTCOMES]
    bounced = sum(1 for t in touches if t["status"] == "bounced")
    bounce_note = f" ({bounced} bounced and never arrived)" if bounced else ""
    if not responses:
        return f"**No reply to any of the {len(touches)} touches so far**{bounce_note}; {last_note}."
    latest = max(responses, key=lambda t: t["occurred_at_utc"])
    return (
        f"**They responded to {len(responses)} of {len(touches)} touches**{bounce_note}: most recently they "
        f"{_RESPONSE_OUTCOMES[latest['outcome']]} on {latest['occurred_at_utc'][:10]}; {last_note}."
    )


def touch_line(ctx: Any, t: dict[str, Any], *, final: bool) -> str:
    """'- 2031-03-29 Built-in reminder email to Nerys Umber about QL-01702: delivered, no reply (simulated)'."""
    names = {c["contact_id"]: c["name"] for c in ctx.contacts}
    numbers = {i["invoice_id"]: str(i["number"]) for i in ctx.invoices}
    who = names.get(t.get("contact_id") or "", "the customer")
    about = f" about {numbers[t['invoice_id']]}" if t.get("invoice_id") in numbers else ""
    what = mechanism_label(t["mechanism"])
    return (
        f"- `{t['occurred_at_utc'][:10]}` {what} to **{who}**{about}: {touch_phrase(t['status'], t['outcome'], final=final)}"
        f"{SIMULATED_TAG if t.get('is_historical') else ''}"
    )


def _clock_note(ctx: Any) -> str:
    """Say so when the virtual clock has moved past the export date the window is anchored on."""
    today = str(ctx.oltp_snapshot.get("current_utc") or ctx.as_of_date)[:10]
    if today <= str(ctx.as_of_date)[:10]:
        return ""
    return (
        f"\n\n_Bank settlements come from the export, which ends on `{ctx.as_of_date}`; the virtual clock is at "
        f"`{today}`. Payments recorded since then lower the balance but are not in a bank payout yet._"
    )


class GetGoldBankSettlementsTool(ReadTool):
    name = "get_gold_bank_settlements"
    description = "Read customer payments and net bank payout settlements from the Gold layer (default last 30 days, or requested multi-month window)."

    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        ctx = tctx.ctx
        curr = ctx.customer_360["currency"]
        # Anchor to the Gold snapshot date, not the virtual clock: balances and aging are as-of this
        # date, and moving the clock must not silently drop payments from the settlement window.
        as_of_date = str(ctx.as_of_date)[:10]
        spec = tctx.frame.slots.period if tctx.frame is not None else PeriodSpec()
        start_date, end_date, window_label = window_from_period(spec, as_of_date)
        window_pays = [s for s in ctx.settlements if s.get("paid_at") and start_date <= s["paid_at"] <= end_date]
        total_paid = sum(int(s["gross_payment_cents"]) for s in window_pays)
        settled_pays = [s for s in window_pays if s["is_settled_in_bank"]]
        total_net = sum(int(s["net_settled_cents"]) for s in settled_pays)
        return {
            "customer_id": ctx.canonical_customer_id,
            "window": f"{start_date}..{end_date}",
            "window_label": window_label,
            "currency": curr,
            "paid_last_30_days_cents": total_paid,
            "settled_net_last_30_days_cents": total_net,
            "payments": [
                {
                    "payment_id": s["payment_id"],
                    "invoice_number": s["invoice_number"],
                    "paid_at": s["paid_at"],
                    "gross_payment_cents": int(s["gross_payment_cents"]),
                    "is_settled_in_bank": s["is_settled_in_bank"],
                    "payout_id": s["payout_id"],
                    "payout_date": s["payout_date"],
                    "fees_cents": int(s["fee_cents"]) + int(s["fee_adjustment_cents"]),
                    "net_settled_cents": int(s["net_settled_cents"]),
                }
                for s in window_pays
            ],
            "has_refund_or_chargeback_flags": any(i["has_refund"] or i["has_chargeback"] for i in ctx.invoices),
        }

    def format_answer(self, tctx: ToolContext) -> str:
        ctx = tctx.ctx
        currency = ctx.customer_360["currency"]
        cust_name = ctx.customer_360["name"]
        data = self.execute(tctx)
        start_date, end_date = data["window"].split("..")
        window_label = data["window_label"]
        pays = data["payments"]
        settled_count = sum(1 for p in pays if p["is_settled_in_bank"])
        unsettled_count = len(pays) - settled_count
        details: list[str] = []
        for p in pays:
            gross = fmt_money(p["gross_payment_cents"], currency)
            if p["is_settled_in_bank"]:
                net = fmt_money(p["net_settled_cents"], currency)
                fees = fmt_money(p["fees_cents"], currency)
                details.append(
                    f"- {p['invoice_number']} (paid {p['paid_at']}): **{gross}** gross "
                    f"-> settled in a bank payout on {p['payout_date']} minus {fees} fees = **{net} net**"
                )
            else:
                details.append(
                    f"- {p['invoice_number']} (paid {p['paid_at']}): **{gross}** gross "
                    f"-> **not yet settled** in a paid bank payout as of {ctx.as_of_date}"
                )
        extra_flag = (
            " Note: account has settlement refund/chargeback adjustments flagged in the billing data."
            if data["has_refund_or_chargeback_flags"]
            else ""
        )
        detail_block = (
            "\n".join(details) if details else f"No payments recorded between `{start_date}` and `{end_date}`."
        )
        return (
            f"In the {window_label} (`{start_date}` to `{end_date}`), **{cust_name}** paid "
            f"**{fmt_money(data['paid_last_30_days_cents'], currency)}** across {len(pays)} payment(s), of which "
            f"**{fmt_money(data['settled_net_last_30_days_cents'], currency)}** net has reached Quellbrook's bank "
            f"({settled_count} settled, {unsettled_count} pending payout):{extra_flag}\n{detail_block}"
            + (f"\n\n_Window used: {window_label}. {WINDOW_HINT}_" if window_label == DEFAULT_WINDOW_LABEL else "")
            + _clock_note(ctx)
        )


class GetCustomerContactsAndTouchHistoryTool(ReadTool):
    name = "get_customer_contacts_and_touch_history"
    description = (
        "Read active Gold contacts (email bounce, SMS consent, local timezone windows) and OLTP touch history."
    )

    def execute(self, tctx: ToolContext) -> dict[str, Any]:
        ctx = tctx.ctx
        return {
            "customer_id": ctx.canonical_customer_id,
            "manual_touches_this_week": ctx.oltp_snapshot["manual_touches_this_week"],
            "runtime_state": ctx.oltp_snapshot["runtime_state"],
            "contacts": [
                {
                    "contact_id": c["contact_id"],
                    "name": c["name"],
                    "role": c["role"],
                    "email": c["email"],
                    "email_valid": c["email_valid"],
                    "email_bounced_at": c["email_bounced_at"],
                    "phone": c["phone"],
                    "sms_consent": c["sms_effective_consent"],
                    "sms_available_now": c["sms_available_now"],
                    "call_available_now": c["call_available_now"],
                    "timezone": c["timezone"],
                    "local_time": c["local_time_label"],
                }
                for c in ctx.contacts
            ],
            "touch_events": ctx.oltp_snapshot["touch_events"][-10:],
        }

    def format_answer(self, tctx: ToolContext) -> str:
        ctx = tctx.ctx
        cust_name = ctx.customer_360["name"]
        touches = ctx.oltp_snapshot["touch_events"]
        if not touches:
            return f"No outreach touches have been recorded for **{cust_name}** yet."
        now = str(ctx.oltp_snapshot.get("current_utc") or ctx.as_of_date)[:10]
        recent_from = (date.fromisoformat(now) - timedelta(days=RECENT_TOUCH_DAYS)).isoformat()
        lines = [touch_line(ctx, t, final=t["occurred_at_utc"][:10] < recent_from) for t in touches[-10:]]
        manual_wk = ctx.oltp_snapshot["manual_touches_this_week"]
        seeded = sum(1 for t in touches if t.get("is_historical"))
        seeded_note = (
            f"\n\n_{seeded} touch(es) before `{ctx.as_of_date}` are **simulated**: the export has no outreach log, so "
            "they were seeded from bounce dates and the standard reminder schedule._"
            if seeded
            else ""
        )
        return (
            f"{touch_synthesis(ctx, touches)}\n\n"
            f"Outreach history for **{cust_name}**: **{len(touches)}** recorded touch(es) "
            f"(**{manual_wk}/2** manual touches used this week):\n" + "\n".join(lines) + seeded_note
        )


def select_gold_read_tools(message: str) -> list[str]:
    """Backward-compatible adapter: the plan is the only read-tool router (ARQ-002 P1-2)."""
    from src.copilot.turn_plan import read_tools_for_phrase

    return list(read_tools_for_phrase(message))
