"""Collections Assistant agent: one `POST /chat` turn, from the plan to the stored answer.

One immutable `TurnPlan` (`turn_plan.py`) decides the route, the reads, the visible tools and whether
the model is called at all. A recognised route is answered from gold and the policy for $0
(`deterministic.py`); only a plan with `requires_llm` reaches the model (`model_calls.py`, `llm_turn.py`),
its time held before and settled after in AltPay. A draft becomes a card in the approval ledger
(`draft_card.py`); the turn's `blocks/1` document is built last and never refuses a turn
(`turn_document.py`); a `client_request_id` runs once (`turn_receipts.py`). Drafts, approvals, the
transcript and turn receipts are the copilot's own state (`store/`, ARCH-10)."""

from __future__ import annotations

import functools
import logging
import time
import uuid
from typing import Any

from altpay import AltPayEngine, altpay_engine
from altpay.client import AltPayClient, LedgerError, ToolboxUnavailableError, ensure_altpay_client
from common.errors import DomainError
from common.money import fmt_money
from common.tracing import SERVICE_CHAT, agent_run_span, internal_span, service_name, set_span_attributes
from src.blocks import chart_specs_from_blocks
from src.config import Settings, settings
from src.copilot.deterministic import CANCEL_COST_MARKER, DeterministicResponder, TurnProgress
from src.copilot.draft_card import issue_draft_card, open_draft_kept_answer, typed_send_refusal
from src.copilot.intent import requires_typed_send
from src.copilot.jev import JevClient, JevRouter, JevRouting
from src.copilot.llm_client import LLMCallResult, LLMClient
from src.copilot.llm_turn import RemoteLLMTurn
from src.copilot.model_calls import ModelCalls
from src.copilot.presentation import humanize_ids
from src.copilot.store import CopilotStore
from src.copilot.tools import ToolContext, ToolRegistry
from src.copilot.turn_document import turn_document
from src.copilot.routing import decide, understand
from src.copilot.routing.step0 import approval_decision as exact_approval_decision
from src.copilot.turn_plan import conversation_state
from src.copilot.turn_receipts import TurnReceipts
from src.copilot.turn_telemetry import TurnRecord, hitl_status, record_turn
from src.knowledge.playbook_kb import PlaybookKB, playbook_kb
from src.knowledge.retriever import HybridRetriever
from src.observability import (
    get_logger,
    get_request_id,
    langfuse_tracer,
    log_event,
    new_request_id,
    observability_scope,
    set_turn_context,
)
from src.receivables.repository import ReceivablesRepository, receivables_repository

__all__ = [
    "CollectionsAgent",
    "langfuse_tracer",  # tests patch the tracer through this module
]


_logger = get_logger("agent")


class CollectionsAgent:
    """Executes strict-tenant-isolated chat turns with gold read tools and HITL approval."""

    def __init__(
        self,
        *,
        app_settings: Settings | None = None,
        store: ReceivablesRepository | None = None,
        engine: AltPayClient | AltPayEngine | None = None,
        kb: PlaybookKB | None = None,
        copilot_store: CopilotStore | None = None,
    ) -> None:
        self._settings = app_settings or settings
        self._store = store or (
            receivables_repository if app_settings is None else ReceivablesRepository(self._settings)
        )
        if engine is not None:
            self._engine = ensure_altpay_client(engine)
        elif self._settings.altpay_base_url:
            self._engine = AltPayClient(base_url=self._settings.altpay_base_url)
        else:
            raw_engine = altpay_engine if app_settings is None else AltPayEngine(self._settings, store=self._store)
            self._engine = AltPayClient(engine=raw_engine)
        # Conversations, drafts, approval attempts and turn receipts: the copilot's own state, never
        # AltPay's (ARCH-10). Its times follow AltPay's virtual clock (draft stamps, claim leases).
        self._copilot = copilot_store or CopilotStore(self._settings)
        self._copilot.set_clock(lambda: str(self._engine.get_clock()["current_utc"]))
        self._kb = kb or (playbook_kb if app_settings is None else PlaybookKB(self._settings))
        self._retriever = HybridRetriever(self._store, self._engine, self._kb)
        self._llm = LLMClient(self._settings)
        self._tools = ToolRegistry()
        self._deterministic = DeterministicResponder(self._tools, self._engine, self._copilot)
        self._llm_turn = RemoteLLMTurn(settings=self._settings, llm=self._llm, tools=self._tools)
        self._models = ModelCalls(
            settings=self._settings,
            altpay=self._engine,
            jev=JevRouter(JevClient(self._settings)),
            llm_turn=self._llm_turn,
        )
        self._receipts = TurnReceipts(self._copilot, self._engine)
        self._trace_service = service_name(SERVICE_CHAT)

    @property
    def _jev(self) -> JevRouter:
        """The Jev pre-router the model calls use (tests swap it for one with a mocked transport)."""
        return self._models.jev

    @_jev.setter
    def _jev(self, router: JevRouter) -> None:
        self._models.jev = router

    @property
    def copilot_store(self) -> CopilotStore:
        return self._copilot

    # Entry point ------------------------------------------------------------------------------------
    def handle_chat(
        self,
        *,
        customer_id: str,
        message: str,
        conversation_id: str | None = None,
        simulated_model_seconds: float | None = None,
        approval_id: str | None = None,
        require_approval_target: bool = False,
        invoice_number: str | None = None,
        origin_tab: str | None = None,
        client_request_id: str | None = None,
    ) -> dict[str, Any]:
        """Execute a complete scoped chat turn with Gold Read Tools, OKF RAG, and HITL Approval.

        A turn carrying a `client_request_id` is claimed atomically before any model call or side effect
        (ARCH-21): a duplicate arriving while it runs gets a 409 "still being processed"; one arriving
        after gets the stored answer (no model call, no charge, nothing executed twice)."""
        canon_cid = self._store.resolve_customer_id(customer_id)
        if not canon_cid:
            raise LedgerError(404, f"Unknown or soft-deleted customer_id: {customer_id}")
        conv_id = conversation_id or f"conv_{uuid.uuid4().hex[:10]}"
        trace_id = get_request_id() or new_request_id()
        with observability_scope(request_id=trace_id, customer_id=canon_cid, conversation_id=conv_id):
            set_turn_context(customer_id=canon_cid, conversation_id=conv_id)
            # One `agent.run` span per turn (WS3b): its children are the `llm.call` and `tool.call`
            # spans of this same execution. `agent_run_span` continues the `TRACEPARENT` seeded by
            # `hkit run start` when present, so hkit and copilot spans share one trace id.
            with agent_run_span(
                customer_id=canon_cid,
                approval_id=approval_id,
                conversation_id=conv_id,
                turn_id=trace_id,
                **{"copilot.turn": "copilot.turn"},
            ):
                return self._claim_and_run_turn(
                    message=message,
                    canon_cid=canon_cid,
                    conv_id=conv_id,
                    trace_id=trace_id,
                    approval_id=approval_id,
                    require_approval_target=require_approval_target,
                    simulated_model_seconds=simulated_model_seconds,
                    invoice_number=invoice_number,
                    origin_tab=origin_tab,
                    client_request_id=client_request_id,
                )

    def _claim_and_run_turn(
        self,
        *,
        message: str,
        canon_cid: str,
        conv_id: str,
        trace_id: str,
        approval_id: str | None,
        require_approval_target: bool,
        simulated_model_seconds: float | None,
        invoice_number: str | None,
        origin_tab: str | None,
        client_request_id: str | None,
    ) -> dict[str, Any]:
        """Claim the turn's `client_request_id` (ARCH-21), then run or replay the turn once."""
        targeted = approval_id is not None
        approval_decision = exact_approval_decision(message)  # step 0: an exact, unhedged decision phrase only
        if targeted and approval_decision is None:
            raise LedgerError(422, "A targeted approval requires an explicit approval or rejection.")
        if require_approval_target and not targeted and approval_decision is not None:
            raise LedgerError(409, "Use the current approval card to approve or reject a draft.")
        progress = TurnProgress()
        turn = functools.partial(
            self._run_turn,
            progress=progress,
            canon_cid=canon_cid,
            conv_id=conv_id,
            trace_id=trace_id,
            message=message,
            approval_decision=approval_decision,
            approval_id=approval_id,
            require_approval_target=require_approval_target,
            simulated_model_seconds=simulated_model_seconds,
            invoice_number=invoice_number,
            origin_tab=origin_tab,
        )
        try:
            if not client_request_id:
                return turn()
            return self._receipts.run(
                customer_id=canon_cid,
                conversation_id=conv_id,
                client_request_id=client_request_id,
                message=message,
                trace_id=trace_id,
                approval_decision=approval_decision,
                progress=progress,
                turn=turn,
            )
        except Exception as error:
            # Never a 5xx after a charge or an action: the turn is stored and answered with what happened.
            # A refusal (4xx) stays a refusal; AltPay unavailable is one only before any effect.
            refusal = isinstance(error, DomainError) and not isinstance(error, ToolboxUnavailableError)
            if refusal or not progress.has_effects:
                raise
            return self._receipts.answer_failed_turn(
                customer_id=canon_cid,
                conversation_id=conv_id,
                trace_id=trace_id,
                message=message,
                progress=progress,
                error=error,
                invoice_number=invoice_number,
                origin_tab=origin_tab,
            )

    # The turn -------------------------------------------------------------------------------------
    def _run_turn(
        self,
        *,
        canon_cid: str,
        conv_id: str,
        trace_id: str,
        message: str,
        approval_decision: str | None,
        approval_id: str | None,
        require_approval_target: bool,
        simulated_model_seconds: float | None,
        invoice_number: str | None,
        origin_tab: str | None,
        progress: TurnProgress,
    ) -> dict[str, Any]:
        """One chat turn, run once (the caller has claimed its client_request_id, if any)."""
        targeted = approval_id is not None
        model_calls = progress.model_calls  # billed model time is a side effect of the turn
        budget_degraded = False
        t_start = time.perf_counter()
        existing_pending = self._copilot.get_open_approval(canon_cid, conv_id)
        if approval_id is not None and (existing_pending or {}).get("approval_id") != approval_id:
            raise LedgerError(409, "This approval is no longer open for this customer and conversation.")
        # Correlate the active `agent.run` span with the draft this turn reads or decides on (WS3b).
        set_span_attributes(
            **{
                "quellbrook.customer_id": canon_cid,
                "quellbrook.conversation_id": conv_id,
                "quellbrook.approval_id": (existing_pending or {}).get("approval_id"),
                "copilot.approval_decision": approval_decision,
            }
        )
        history = self._copilot.recent_messages(canon_cid, conv_id)
        t_ret0 = time.perf_counter()
        ctx = self._retriever.retrieve(canon_cid, message)
        retrieve_ms = (time.perf_counter() - t_ret0) * 1000.0
        now_utc = ctx.oltp_snapshot["current_utc"]
        progress.now_utc = now_utc

        if not targeted and simulated_model_seconds is not None:
            # Chaos/latency testing hook: bill one synthetic model call of the given duration
            # (billed up front so a 402 never lands after a write side effect).
            self._models.billing.bill_simulated(model_calls, float(simulated_model_seconds), canon_cid, conv_id)

        t_jev0 = time.perf_counter()
        routing: JevRouting | None = None
        if not targeted and self._jev.enabled and simulated_model_seconds is None:
            with internal_span(self._trace_service, "llm.jev_route", **{"llm.purpose": "jev_routing"}):
                routing, approval_decision, budget_degraded = self._models.route_with_jev(
                    message=message,
                    customer_id=canon_cid,
                    conversation_id=conv_id,
                    customer_name=ctx.customer_360["name"],
                    existing_pending=existing_pending,
                    approval_decision=approval_decision,
                    require_approval_target=require_approval_target,
                    model_calls=model_calls,
                )
        jev_ms = (time.perf_counter() - t_jev0) * 1000.0
        # Parse once (routing.understand): the only place this turn's text is read for routing. One immutable plan
        # (routing.decide) then fixes the route, reads, tool visibility and model use, from request state only
        # (never from model output), after Jev's restrict-only signals and any Jev-confirmed decision are known.
        frame = understand(
            message,
            conversation_state(
                pending_draft=existing_pending,
                context=ctx,
                history=history,
                approval_decision=approval_decision,
                targeted_approval=targeted,
                injection=bool(routing is not None and routing.injection_suspected),
                cross_customer=bool(ctx.other_customer_detected),
            ),
        )
        injection_flag = frame.injection
        plan = decide(
            frame,
            existing_pending,
            routing=routing,
            llm_available=(
                self._settings.llm_mode in {"auto", "remote"}
                and self._llm.can_call_remote
                and simulated_model_seconds is None
            ),
            customer_id=canon_cid,
        )
        tctx = ToolContext(ctx=ctx, altpay=self._engine, frame=frame, history=history)
        # One server-side approval gate (ARCH-17): a draft that will certainly cause a complaint or
        # churn runs only on the typed SEND (chat text or the card); "Approve" leaves it open, unclaimed.
        send_refusal = (
            typed_send_refusal(existing_pending)
            if approval_decision == "approve"
            and existing_pending is not None
            and requires_typed_send(existing_pending)
            and not frame.typed_send
            else None
        )

        answer: str | None = None
        actions: list[dict[str, Any]] = []
        pending_approval: dict[str, Any] | None = None
        gold_tools_used: list[str] = []
        llm_provider = "deterministic"
        llm_ms = 0.0
        llm_calls: list[LLMCallResult] = []  # this turn's own call, never shared client state (ARCH-11)
        # The plan is the single gate for model use: deterministic turns spend zero model budget.
        if plan.requires_llm and plan.guard is None and send_refusal is None:
            # A child span only when the model really runs (ATR-T02: deterministic turns have none).
            with internal_span(
                self._trace_service, "llm.call", **{"llm.model": self._settings.llm_model, "llm.purpose": "answer"}
            ) as llm_span:
                called = self._models.call_llm(
                    tctx,
                    plan,
                    pending_draft=existing_pending,
                    customer_id=canon_cid,
                    conversation_id=conv_id,
                    model_calls=model_calls,
                    llm_calls=llm_calls,
                    llm_span=llm_span,
                )
                set_span_attributes(llm_span, **{"llm.outcome": "degraded" if called is None else "answered"})
            if called is None:
                budget_degraded = True
            else:
                answer, gold_tools_used, llm_provider, llm_ms = called  # the model never drafts (ARCH-44)

        if send_refusal is not None:
            answer = send_refusal
        if answer is None:
            answer, actions, pending_approval, gold_tools_used = self._deterministic.answer(
                tctx,
                plan,
                approval_decision=approval_decision,
                open_pending=existing_pending,
                conversation_id=conv_id,
                approval_id=approval_id,
                progress=progress,
            )
            llm_provider = "deterministic"

        still_open = self._copilot.get_open_approval(canon_cid, conv_id) if pending_approval is not None else None
        if pending_approval is not None and still_open is not None:
            # Never replace a draft that is still open (or failed, retryable) with a new one (ARCH-39): say so
            # and keep it. A stale draft this turn just consumed is not open, so its fresh redraft is issued.
            answer, pending_approval = open_draft_kept_answer(still_open, pending_approval), None
        if pending_approval is not None:
            pending_approval, answer = issue_draft_card(
                altpay=self._engine,
                copilot=self._copilot,
                pending=pending_approval,
                answer=answer,
                requested_tools=frame.slots.requested_tools,
                ctx=ctx,
                customer_id=canon_cid,
                conversation_id=conv_id,
            )
            progress.notes.append(
                f"a new draft was issued: **{pending_approval.get('title')}** (still waiting for you)"
            )
            # The draft issued in this turn is the approval this `agent.run` is correlated with.
            # (Targeted decision turns already carry the requested approval_id from handle_chat.)
            set_span_attributes(
                **{
                    "approval.id": pending_approval.get("approval_id"),
                    "quellbrook.approval_id": pending_approval.get("approval_id"),
                }
            )

        # Show QL-… numbers and contact names, never internal IDs.
        answer = humanize_ids(answer, ctx)
        measured_seconds = time.perf_counter() - t_start
        model_cost_cents = sum(int(c["cost_cents"]) for c in model_calls)
        if approval_decision == "reject" and CANCEL_COST_MARKER in answer:
            cost_note = (
                f"Model time for this turn cost {fmt_money(model_cost_cents)} from the weekly budget."
                if model_cost_cents
                else "Nothing was charged."
            )
            answer = answer.replace(CANCEL_COST_MARKER, cost_note)
        elapsed_ms = max(1, int(round(measured_seconds * 1000)))
        budget_after = {k: v for k, v in self._engine.get_budget().items() if k != "recent_entries"}

        guarded = injection_flag or bool(ctx.other_customer_detected)
        block_document, charts = turn_document(
            ctx=ctx,
            plan=plan,
            routing=routing,
            answer=answer,
            gold_tools_used=gold_tools_used,
            actions=actions,
            pending_approval=pending_approval,
            guarded=guarded,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
            suggestions=progress.suggestions,
        )
        answer = str(block_document["blocks"][0]["payload"]["text"])  # the prose exactly as stored and shown

        # Only recorded tool results stay in actions_json (actions that ran are recorded even when the
        # turn also re-drafted, ARCH-20). Charts and the draft are blocks.
        self._copilot.append_turn(
            conversation_id=conv_id,
            customer_id=canon_cid,
            role="user",
            content=message,
            created_at_utc=now_utc,
            invoice_number=invoice_number,
            origin_tab=origin_tab,
        )
        progress.user_turn_stored = True
        self._copilot.append_turn(
            conversation_id=conv_id,
            customer_id=canon_cid,
            role="assistant",
            content=answer,
            actions=list(actions),
            blocks=block_document,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
            created_at_utc=now_utc,
        )
        progress.turn_stored = True

        okf_sources = list(dict.fromkeys(c.doc_id for c in ctx.okf_chunks))
        plan_summary = plan.summary()
        record = TurnRecord(
            trace_id=trace_id,
            customer_id=canon_cid,
            conversation_id=conv_id,
            message=message,
            answer=answer,
            llm_provider=llm_provider,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
            measured_seconds=measured_seconds,
            retrieve_ms=retrieve_ms,
            jev_ms=jev_ms,
            llm_ms=llm_ms,
            gold_tools_used=gold_tools_used,
            okf_sources=okf_sources,
            charts=charts,
            actions=actions,
            pending_approval=pending_approval,
            hitl_status=hitl_status(pending_approval, send_refusal is not None, approval_decision),
            injection=injection_flag,
            other_customer=bool(ctx.other_customer_detected),
            routing=routing,
            llm_calls=llm_calls,
            turn_plan=plan_summary,
        )
        # The read tools are re-run for the trace only when Langfuse is configured (ARCH-15).
        try:
            record_turn(
                record,
                self._settings,
                lambda names: {
                    name: self._tools.execute_read_tool(tctx, name) for name in names if self._tools.has_read_tool(name)
                },
            )
        except Exception as error:  # telemetry never fails a turn that is already stored
            log_event(_logger, logging.ERROR, "turn_telemetry_failed", error=type(error).__name__)

        return {
            "answer": answer,
            "schema": block_document["schema"],
            "blocks": block_document["blocks"],
            "conversation_id": conv_id,
            "trace_id": trace_id,
            "customer_id": canon_cid,
            "customer_name": ctx.customer_360["name"],
            "actions": actions,
            # charts and the approval card are projections of the same block document.
            "charts": chart_specs_from_blocks(block_document),
            "pending_approval": pending_approval,
            # The draft still waiting for a decision after this turn (drafted now or earlier), so an
            # API client sees it is still open even when this turn drafted nothing (UX-14).
            "open_approval": pending_approval or self._copilot.get_open_approval(canon_cid, conv_id),
            "gold_tools_used": gold_tools_used,
            "model_cost_cents": model_cost_cents,
            "elapsed_ms": elapsed_ms,
            "stage_timings_ms": record.stage_timings_ms,
            "budget": budget_after,
            "model_calls": model_calls,
            "budget_degraded": budget_degraded,
            "okf_sources": okf_sources,
            "llm_provider": llm_provider,
            "jev_routing": routing.summary() if routing is not None else None,
            "turn_plan": plan_summary,
            # Buttons for the next message (UI): "Draft it" on a preview, "X or Y?" chips on a clarify turn. Each
            # sends a canonical phrase that routes deterministically (routing/canonical.py).
            "suggestions": list(progress.suggestions),
        }
