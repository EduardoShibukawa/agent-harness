"""Deterministic, Gold/OLTP-grounded chart specifications for /chat responses."""

from __future__ import annotations

from typing import Any

from src.copilot.routing.slots import PeriodSpec
from src.copilot.tools.base import mechanism_label
from src.knowledge.retriever import HybridContext


# The official CON-001 / data/meta.json buckets, read from gold's `aging_bucket` (never recomputed here),
# in the same order and wording as the Overview tab.
AGING_BUCKETS = (
    ("1-30", "1-30 days overdue", "amber"),
    ("31-60", "31-60 days overdue", "amber"),
    ("61-90", "61-90 days overdue", "red"),
    ("90+", "90+ days overdue", "rose"),
)


def build_aging_chart(ctx: HybridContext) -> dict[str, Any]:
    """Build an open balance aging breakdown chart (current + the four official overdue buckets)."""
    curr = ctx.customer_360.get("currency", "USD")
    buckets = [{"key": "current", "label": "Current (not due)", "cents": 0, "tone": "emerald"}] + [
        {"key": key, "label": label, "cents": 0, "tone": tone} for key, label, tone in AGING_BUCKETS
    ]
    by_key = {b["key"]: b for b in buckets}
    for inv in ctx.open_invoices:
        amt = int(inv.get("effective_outstanding_cents") or 0)
        if amt <= 0:
            continue
        key = str(inv.get("aging_bucket") or "") if inv.get("effective_is_overdue") else "current"
        if key not in by_key:  # a bucket label gold does not use: place it by days past due (CON-001)
            dpd = int(inv.get("days_past_due") or 0)
            key = "1-30" if dpd <= 30 else "31-60" if dpd <= 60 else "61-90" if dpd <= 90 else "90+"
        by_key[key]["cents"] += amt

    total = sum(b["cents"] for b in buckets) or 1
    items = [
        {
            "label": b["label"],
            "value_cents": b["cents"],
            "pct": round((b["cents"] / total) * 100, 1) if ctx.effective_outstanding_cents > 0 else 0.0,
            "tone": b["tone"],
        }
        for b in buckets
    ]
    return {
        "id": "aging_breakdown",
        "type": "horizontal_bars",
        "title": "Balance & Aging Breakdown",
        "total_cents": ctx.effective_outstanding_cents,
        "currency": curr,
        "footer_label": "Max Days Past Due",
        "footer_value": f"{int(ctx.customer_360.get('max_days_past_due') or 0)}d",
        "items": items,
    }


def build_settlement_chart(ctx: HybridContext, period: PeriodSpec | None = None) -> dict[str, Any]:
    """Build a Paid vs. Net Settled in Bank chart for the requested window (default 30d)."""
    from src.copilot.tools.read_tools import window_from_period

    c360 = ctx.customer_360
    curr = c360.get("currency", "USD")
    # Same anchor as the read tool: the Gold snapshot's as-of date, never the virtual clock.
    as_of_date = str(ctx.as_of_date)[:10]
    start_date, end_date, window_label = window_from_period(period or PeriodSpec(), as_of_date)
    pays = [s for s in ctx.settlements if s.get("paid_at") and start_date <= s["paid_at"] <= end_date]
    if window_label.startswith("last 30 days"):
        gross = int(c360.get("paid_last_30_days_cents") or 0)
        net = int(c360.get("settled_net_last_30_days_cents") or 0)
        title = "Paid vs. Net Settled (30d)"
    else:
        gross = sum(int(s.get("gross_payment_cents") or 0) for s in pays)
        net = sum(int(s.get("net_settled_cents") or 0) for s in pays if s.get("is_settled_in_bank"))
        title = f"Paid vs. Net Settled ({window_label})"
    refunds = sum(int(s.get("refund_cents") or 0) for s in pays)
    chargebacks = sum(int(s.get("chargeback_cents") or 0) for s in pays)
    # Payments not yet in a bank payout are pending, not lost: keep them apart from real deductions
    # (fees, fee adjustments, refunds, chargebacks).
    pending = sum(int(s.get("gross_payment_cents") or 0) for s in pays if not s.get("is_settled_in_bank"))
    deductions = max(0, gross - net - pending)
    settled_gross = gross - pending
    efficiency = round((net / settled_gross) * 100, 1) if settled_gross > 0 else 0.0

    return {
        "id": "paid_vs_settled",
        "type": "settlement_split",
        "title": title,
        "currency": curr,
        "efficiency_pct": efficiency,
        "gross_cents": gross,
        "pending_cents": pending,
        "deductions_cents": deductions,
        "refunds_cents": refunds,
        "chargebacks_cents": chargebacks,
        "net_cents": net,
        "footer_label": "Net / settled gross",
        "footer_value": f"{efficiency:.1f}%",
    }


def build_outreach_chart(ctx: HybridContext) -> dict[str, Any]:
    """Build a channel cost & touch summary chart from OLTP touch_events."""
    touches = ctx.oltp_snapshot.get("touch_events") or []
    by_mech: dict[str, dict[str, int]] = {}
    for t in touches:
        mech = str(t.get("mechanism") or "other")
        entry = by_mech.setdefault(mech, {"count": 0, "cost_cents": 0})
        entry["count"] += 1
        entry["cost_cents"] += int(t.get("cost_cents") or 0)

    total_cost = sum(v["cost_cents"] for v in by_mech.values()) or 1
    items = [
        {
            "label": f"{mechanism_label(mech)} ({v['count']}x)",
            "value_cents": v["cost_cents"],
            "pct": round((v["cost_cents"] / total_cost) * 100, 1) if total_cost > 0 else 0.0,
            "tone": "indigo" if mech == "email" else ("emerald" if mech == "sms" else "amber"),
        }
        for mech, v in sorted(by_mech.items())
    ]
    return {
        "id": "outreach_summary",
        "type": "horizontal_bars",
        "title": "Outreach Cost by Channel",
        "total_cents": sum(v["cost_cents"] for v in by_mech.values()),
        "currency": "USD",
        "footer_label": "Manual Touches This Week",
        "footer_value": f"{int(ctx.oltp_snapshot.get('manual_touches_this_week') or 0)}/2",
        "items": items,
    }


def build_chat_charts(
    ctx: HybridContext,
    hints: frozenset[str],
    gold_tools_used: list[str],
    *,
    period: PeriodSpec | None = None,
    skip: bool = False,
) -> list[dict[str, Any]]:
    """Select and build 1-2 grounded charts relevant to the question (`hints` = the Frame's `charts` slot)."""
    wants_chart_explicit = "explicit" in hints
    if skip and not wants_chart_explicit:
        return []
    tools = set(gold_tools_used or [])
    charts: list[dict[str, Any]] = []
    wants_aging = (
        wants_chart_explicit
        or bool(tools & {"get_customer_balance", "get_invoices", "get_gold_customer_balance_and_invoices"})
        or "aging" in hints
    )
    wants_settlement = (
        wants_chart_explicit
        or bool(tools & {"get_settlement_status", "get_gold_bank_settlements"})
        or "settlement" in hints
    )
    wants_outreach = bool(tools & {"get_contacts_and_touches", "get_customer_contacts_and_touch_history"}) or (
        "outreach" in hints
    )

    if wants_aging:
        charts.append(build_aging_chart(ctx))
    if wants_settlement:
        charts.append(build_settlement_chart(ctx, period))
    if wants_outreach and len(charts) < 2 and ctx.oltp_snapshot.get("touch_events"):
        charts.append(build_outreach_chart(ctx))

    return charts[:2]
