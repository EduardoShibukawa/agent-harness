"""The two model calls a turn may make, each held before and settled after (CORRECTNESS-01).

Jev, the restrict-only pre-router (one batched call per turn), and the plan's LLM call. A call whose
worst case the weekly budget cannot hold is not made: the turn degrades to the deterministic answer."""

from __future__ import annotations

import time
from typing import Any

from altpay.client import AltPayClient, LedgerError
from src.config import Settings
from src.copilot.routing.step0 import is_hedged
from src.copilot.jev import JevRouter, JevRouting
from src.copilot.llm_client import LLM_CONNECT_TIMEOUT_SECONDS, LLMCallResult
from src.copilot.llm_turn import LLM_TIMEOUT_SECONDS, RemoteLLMTurn
from src.copilot.model_billing import ModelTimeBilling
from src.copilot.tools import ToolContext
from src.copilot.turn_plan import TurnPlan


class ModelCalls:
    def __init__(self, *, settings: Settings, altpay: AltPayClient, jev: JevRouter, llm_turn: RemoteLLMTurn) -> None:
        self._settings = settings
        self._altpay = altpay
        self.jev = jev
        self._llm_turn = llm_turn
        self._billing = ModelTimeBilling(altpay)

    @property
    def billing(self) -> ModelTimeBilling:
        return self._billing

    def route_with_jev(
        self,
        *,
        message: str,
        customer_id: str,
        conversation_id: str,
        customer_name: str,
        existing_pending: dict[str, Any] | None,
        approval_decision: str | None,
        require_approval_target: bool,
        model_calls: list[dict[str, Any]],
    ) -> tuple[JevRouting | None, str | None, bool]:
        """(routing or None, the approval decision, whether the budget degraded the turn)."""
        t_jev0 = time.perf_counter()
        jev_hold = self._billing.hold(self._settings.jev_timeout_seconds, customer_id, conversation_id, "jev")
        if jev_hold is None:
            return None, approval_decision, True
        try:
            routing = self.jev.route(message=message, customer_name=customer_name, pending_approval=existing_pending)
        finally:
            # The Jev call happened, so it is billed whatever the turn's outcome (also a 409 below,
            # and also when Jev failed open).
            self._billing.settle(model_calls, jev_hold, "jev", time.perf_counter() - t_jev0, conversation_id)
        if approval_decision is None and existing_pending and routing is not None and not is_hedged(message):
            # A question or a condition ("ok, but …?") is never an approval, even when Jev says so.
            approval_decision = routing.approval_decision
        if require_approval_target and approval_decision is not None:
            raise LedgerError(409, "Use the current approval card to approve or reject a draft.")
        return routing, approval_decision, False

    def call_llm(
        self,
        tctx: ToolContext,
        plan: TurnPlan,
        *,
        pending_draft: dict[str, Any] | None,
        customer_id: str,
        conversation_id: str,
        model_calls: list[dict[str, Any]],
        llm_calls: list[LLMCallResult],
        llm_span: Any = None,
    ) -> tuple[str | None, list[str], str, float] | None:
        """The plan's model call, its worst case held first. None when the budget cannot hold it."""
        llm_hold = self._billing.hold(
            LLM_TIMEOUT_SECONDS + LLM_CONNECT_TIMEOUT_SECONDS, customer_id, conversation_id, "llm"
        )
        if llm_hold is None:
            return None
        t_llm0 = time.perf_counter()
        settled: list[bool] = []

        def bill_llm(secs: float) -> None:
            self._billing.settle(model_calls, llm_hold, "llm", secs, conversation_id)
            settled.append(True)

        try:
            answer, gold_tools, provider = self._llm_turn.run(
                tctx,
                plan,
                pending_draft=pending_draft,
                budget_remaining_cents=int(self._altpay.get_budget()["remaining_cents"]),
                bill_llm=bill_llm,
                on_call=llm_calls.append,
                llm_span=llm_span,
            )
        finally:
            if not settled:  # no model time was used (deterministic mode, no call made)
                self._billing.release(llm_hold)
        return answer, gold_tools, provider, (time.perf_counter() - t_llm0) * 1000.0
