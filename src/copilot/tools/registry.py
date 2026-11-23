"""Tool Registry coordinating Read Tools and HITL Staged Write Tools."""

from __future__ import annotations

from typing import Any

from altpay.client import LedgerError, ToolboxUnavailableError
from altpay import is_fatigue_refusal

from common.money import fmt_money
from common.tracing import agent_tool_span
from src.copilot.tool_arguments import ArgumentRefusal, validate_model_arguments
from src.copilot.tools.base import ReadTool, StagedWriteTool, ToolContext
from src.copilot.tools.read_tools import (
    GetCustomerContactsAndTouchHistoryTool,
    GetGoldBankSettlementsTool,
    GetGoldCustomerBalanceAndInvoicesTool,
    GetGoldOldestOverdueInvoiceTool,
)
from src.copilot.tools.write_tools import (
    OfferAutopayTool,
    PlaceOutboundCallTool,
    ProposePaymentPlanTool,
    ScheduleMessageTool,
    SendPaymentLinkReminderTool,
    SetReminderScheduleTool,
)


_DONE_LABELS = {
    "create_payment_link": "a payment link",
    "propose_payment_plan": "a payment plan (offered)",
    "offer_autopay": "an Auto-Pay offer (offered)",
}


def _done_labels(done: list[dict[str, Any]]) -> str:
    return ", ".join(_DONE_LABELS.get(str(a.get("tool")), str(a.get("tool"))) for a in done)


class ToolRegistry:
    """Central registry dispatching tenant-scoped read tools and two-phase HITL write tools."""

    def __init__(self) -> None:
        # Imported here: next_best_action builds on tools.base, so a module-level import would make the
        # package import order matter (importing next_best_action first would be circular).
        from src.copilot.next_best_action import GetNextBestActionFactsTool

        read_list: list[ReadTool] = [
            GetGoldCustomerBalanceAndInvoicesTool(),
            GetGoldOldestOverdueInvoiceTool(),
            GetGoldBankSettlementsTool(),
            GetCustomerContactsAndTouchHistoryTool(),
            GetNextBestActionFactsTool(),
        ]
        write_list: list[StagedWriteTool] = [
            SendPaymentLinkReminderTool(),
            PlaceOutboundCallTool(),
            ProposePaymentPlanTool(),
            OfferAutopayTool(),
            SetReminderScheduleTool(),
            ScheduleMessageTool(),
        ]
        self._read_tools: dict[str, ReadTool] = {t.name: t for t in read_list}
        self._write_tools: dict[str, StagedWriteTool] = {t.name: t for t in write_list}

    def read_tools_schema(self) -> list[dict[str, Any]]:
        return [t.schema() for t in self._read_tools.values()]

    def has_read_tool(self, name: str) -> bool:
        return name in self._read_tools

    def has_write_tool(self, name: str) -> bool:
        return name in self._write_tools

    def execute_read_tool(self, tctx: ToolContext, tool_name: str) -> dict[str, Any]:
        tool = self._read_tools.get(tool_name)
        if tool is None:
            tool = self._read_tools["get_gold_customer_balance_and_invoices"]
        with agent_tool_span(tool.name) as span:
            if span is not None:
                span.set_attribute("tool.kind", "read")
            return tool.execute(tctx)

    def format_read_tool_answer(self, tctx: ToolContext, tool_name: str) -> str:
        tool = self._read_tools.get(tool_name)
        if tool is None:
            tool = self._read_tools["get_gold_customer_balance_and_invoices"]
        # English deterministic turns format straight from the retrieved context (ARCH-15: no
        # duplicate read); that formatting IS the tool's execution for this path, so it gets the
        # same WS1 hook.pre/hook.post span as `execute_read_tool` (WS3b).
        with agent_tool_span(tool.name) as span:
            if span is not None:
                span.set_attribute("tool.kind", "read")
            return tool.format_answer(tctx)

    def stage_write_tool(
        self,
        tctx: ToolContext,
        tool_name: str,
        **kwargs: Any,
    ) -> tuple[str, dict[str, Any] | None]:
        tool = self._write_tools.get(tool_name)
        if tool is None:
            return f"Unknown write tool '{tool_name}'.", None
        refusal = self._refuse_foreign_or_closed_invoices(tctx)
        if refusal:
            return refusal, None
        # One `tool.call` span per staged write: the draft stage is the gated, observable side effect
        # (execution happens later on the approval decision, and writes its own results).
        with agent_tool_span(tool.name) as span:
            if span is not None:
                span.set_attribute("tool.kind", "write.stage")
            answer, pending = tool.stage(tctx, **kwargs)
            if span is not None and pending is not None:
                # `_draft` assigns the approval id at stage time and `issue_approval` persists that
                # same id, so the staging span can carry the exact approval it produced (WS3b).
                aid = pending.get("approval_id")
                if aid:
                    span.set_attribute("approval.id", str(aid))
            return answer, pending

    @staticmethod
    def _refuse_foreign_or_closed_invoices(tctx: ToolContext) -> str | None:
        """Refuse explicitly when the collector named an invoice that is not this customer's open invoice."""
        ref = tctx.frame.slots.invoices if tctx.frame is not None else None
        named = set(ref.ids) if ref is not None and ref.kind == "ids" else set()
        if not named:
            return None
        cust = tctx.ctx.customer_360["name"]
        by_ref = {}
        for inv in tctx.ctx.invoices:
            by_ref[inv["invoice_id"].lower()] = inv
            by_ref[str(inv["number"]).upper()] = inv
        open_ids = {i["invoice_id"] for i in tctx.ctx.open_invoices}
        foreign = sorted(r for r in named if r not in by_ref)
        if foreign:
            return (
                f"I can't do that: {', '.join(f'`{r}`' for r in foreign)} is not an invoice of **{cust}**. "
                "This conversation is scoped to the customer in `X-Customer-Id`, so links, plans and reminders can only "
                f"cover {cust}'s own open invoices. Switch to the other customer to act on their invoice."
            )
        closed = sorted({by_ref[r]["number"] for r in named if by_ref[r]["invoice_id"] not in open_ids})
        if closed:
            return f"I can't do that: {', '.join(closed)} has no open balance for **{cust}**, so there is nothing to collect on it."
        return None

    def stage_llm_tool_call(
        self,
        tctx: ToolContext,
        tool_name: str,
        args: dict[str, Any],
    ) -> tuple[str, dict[str, Any] | None]:
        """Translate LLM function-call arguments into a strictly validated HITL stage call.

        Every model-provided argument passes through the same validator (ARQ-002 P2-2). An invalid
        value returns a typed refusal: no "best guess" invoice/contact and no side effect.
        """
        validated = validate_model_arguments(tctx, tool_name, args)
        if isinstance(validated, ArgumentRefusal):
            return validated.message, None
        return self.stage_write_tool(tctx, tool_name, **validated.values)

    @staticmethod
    def has_prior_side_effect(tctx: ToolContext, pending: dict[str, Any]) -> bool:
        """True when a prior attempt for this approval already recorded a touch or scheduled message in AltPay."""
        aid = str(pending.get("approval_id") or "").strip()
        idem_key = str(pending.get("idempotency_key") or (f"apr_{aid}" if aid else "")).strip()
        if not idem_key:
            return False
        snap = tctx.ctx.oltp_snapshot
        for row in snap.get("touch_events") or []:
            if row.get("idempotency_key") == idem_key:
                return True
        for row in snap.get("scheduled_messages") or []:
            if row.get("idempotency_key") == idem_key:
                return True
        return False

    def check_stale(
        self,
        tctx: ToolContext,
        pending: dict[str, Any],
    ) -> tuple[str, dict[str, Any] | None] | None:
        """Return (stale_answer, fresh_draft) when the draft is out of date, or None when it can run."""
        if self.has_prior_side_effect(tctx, pending):
            return None
        tool_name = str(pending.get("tool") or "")
        tool = self._write_tools.get(tool_name)
        if tool is None:
            return None
        reasons = tool.stale_reasons(tctx, pending)
        if not reasons:
            return None
        fresh_answer, fresh = tool.stage(tctx, **tool.restage_kwargs(tctx, pending))
        lead = (
            f"**This draft is out of date**, so I did not run it: {'; '.join(reasons)}. "
            "Nothing was sent and nothing was charged."
        )
        follow = (
            "Here is a fresh draft based on the account as it is now:"
            if fresh is not None
            else "A new draft is not possible right now:"
        )
        return f"{lead}\n\n{follow}\n\n{fresh_answer}", fresh

    def execute_claimed_approval(
        self,
        tctx: ToolContext,
        pending: dict[str, Any],
    ) -> tuple[str, list[dict[str, Any]], dict[str, Any] | None, str | None]:
        """Run an already-claimed draft and return (answer, executed_actions, fresh_draft, failure_error)."""
        tool_name = str(pending.get("tool") or "")
        tool = self._write_tools.get(tool_name)
        if tool is None:
            return "Unable to execute unknown pending action.", [], None, f"Unknown write tool '{tool_name}'."
        stale = self.check_stale(tctx, pending)
        if stale is not None:
            stale_ans, fresh = stale
            return stale_ans, [], fresh, None
        try:
            ans, executed, err = self._execute_checked_with_status(
                tctx, tool, pending, prior_side_effect=self.has_prior_side_effect(tctx, pending)
            )
        except LedgerError as refusal:
            # AltPay re-decided fatigue inside the send and it is now worse than the card said
            # (JUDGE-A-18): nothing was sent or charged, so the draft is out of date and a fresh one is
            # offered for a new decision. Free steps already recorded (a plan) are kept (ARCH-20).
            done = list(getattr(refusal, "done", []))
            tctx.ctx.oltp_snapshot = tctx.altpay.get_customer_oltp_snapshot(tctx.ctx.canonical_customer_id)
            fresh_answer, fresh = tool.stage(tctx, **tool.restage_kwargs(tctx, pending))
            lead = (
                f"**This draft is out of date**, so I did not run it: AltPay re-checked the touch count when "
                f"sending: {refusal.detail}. Nothing was sent and nothing was charged."
                + (f" Already recorded before the refusal: {_done_labels(done)} (free, not delivered)." if done else "")
            )
            follow = (
                "Here is a fresh draft based on the account as it is now:"
                if fresh is not None
                else "A new draft is not possible right now:"
            )
            return f"{lead}\n\n{follow}\n\n{fresh_answer}", done, fresh, None
        return ans, executed, None, err

    @staticmethod
    def _execute_checked_with_status(
        tctx: ToolContext,
        tool: StagedWriteTool,
        pending: dict[str, Any],
        *,
        prior_side_effect: bool = False,
    ) -> tuple[str, list[dict[str, Any]], str | None]:
        tool_name = tool.name
        # Re-check the budget right before executing so nothing is created when the send would be refused.
        # On a retry after the side effect already ran, the budget was already debited under the idempotency key.
        cost = int(pending.get("cost_cents") or 0)
        if not prior_side_effect and cost > 0:
            try:
                remaining = int(tctx.altpay.get_budget()["remaining_cents"])
            except ToolboxUnavailableError as err:
                # AltPay is down before anything ran (ARCH-28): a failed attempt, never "the action ran".
                return (
                    f"Could not run **{pending.get('title', tool_name)}**: AltPay is temporarily unavailable "
                    f"({err.detail}). Nothing was sent and nothing was charged. The draft is saved as failed — "
                    "click **Try again** to retry safely.",
                    [],
                    err.detail,
                )
            if cost > remaining:
                error_detail = (
                    f"Insufficient weekly budget: requires {fmt_money(cost)}, remaining {fmt_money(remaining)}."
                )
                return (
                    f"Not executed: **{pending.get('title', tool_name)}** costs {fmt_money(cost)} but only "
                    f"{fmt_money(remaining)} of this week's budget remains. Nothing was created or sent and nothing was charged. "
                    "Try again after the weekly budget resets (Monday 00:00 UTC).",
                    [],
                    error_detail,
                )
        try:
            # The approval's side effect runs inside a `tool.call` span carrying the approval id: this is
            # the execution half of the two-phase write (the draft stage spanned when it was proposed).
            with agent_tool_span(tool.name) as span:
                if span is not None:
                    span.set_attribute("tool.kind", "write.approved")
                    span.set_attribute("approval.id", str(pending.get("approval_id") or ""))
                    span.set_attribute("customer.id", tctx.canonical_customer_id)
                    span.set_attribute("attempt_count", int(pending.get("attempt_count") or 0))
                ans, executed = tool.execute_approved(tctx, pending)
            return ans, executed, None
        except ToolboxUnavailableError as err:
            return (
                f"Could not complete **{pending.get('title', tool_name)}** because AltPay is temporarily unavailable ({err.detail}). "
                "The draft is saved as failed — click **Try again** to retry safely without duplicating any action.",
                [],
                err.detail,
            )
        except LedgerError as err:
            if is_fatigue_refusal(err):
                raise
            done = list(getattr(err, "done", []))  # earlier steps that ran are returned, never lost (ARCH-20)
            return (
                f"AltPay refused **{pending.get('title', tool_name)}** ({err.status_code}: {err.detail}). "
                + (
                    f"Already recorded before the refusal: {_done_labels(done)}; nothing was sent."
                    if done
                    else "Nothing was created or sent."
                ),
                done,
                f"{err.status_code}: {err.detail}",
            )
        except Exception as err:
            detail = str(err).strip() or type(err).__name__
            return (
                f"Execution failed for **{pending.get('title', tool_name)}** ({detail}). "
                "The draft is still saved — click **Try again** to retry safely without duplicating any side effect.",
                [],
                detail,
            )
