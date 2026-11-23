"""Turn receipts (ARCH-21, ARCH-26): a `client_request_id` runs once, and a retry gets the stored answer.

The receipt is claimed atomically in `copilot.db` before any model call or side effect. A duplicate that
arrives while the turn runs gets a 409 "still being processed"; one that arrives after gets the stored
response. A turn that fails before any effect frees its id; one that fails after an effect stores
`failed_after_effect` with exactly what happened, so a retry never runs it again nor claims nothing ran."""

from __future__ import annotations

import hashlib
import logging
from typing import Any, Callable

from altpay.client import AltPayClient
from common.errors import DomainError
from common.money import fmt_money
from src.blocks import fallback_turn_blocks
from src.copilot.deterministic import TurnProgress
from src.copilot.store import CopilotStore
from src.observability import get_logger, log_event, metrics

_logger = get_logger("agent")

_ACTION_LABELS = {
    "create_payment_link": "a payment link was created",
    "send_email": "an email was sent",
    "send_sms": "an SMS was sent",
    "place_call": "a call was placed",
    "place_outbound_call": "a call was placed",
    "schedule_message": "a message was scheduled",
    "propose_payment_plan": "a payment plan was offered",
    "offer_autopay": "an Auto-Pay offer was recorded",
    "set_reminder_schedule": "the reminder schedule was changed",
}


def message_digest(message: str) -> str:
    return hashlib.sha256(message.encode("utf-8")).hexdigest()


def failed_after_effect_answer(progress: TurnProgress, error: BaseException) -> str:
    """What a retry of a turn that failed after a side effect is told (ARCH-26): exactly what happened.

    The headline depends on whether an AltPay action really ran (ARCH-28): a turn that only billed
    model time or issued a draft never claims that "the action ran"."""
    ran = [_ACTION_LABELS.get(str(a.get("tool")), f"{a.get('tool')} ran") for a in progress.actions]
    ran += progress.notes
    cost = sum(int(c.get("cost_cents") or 0) for c in progress.model_calls)
    if cost:
        ran.append(f"model time was billed ({fmt_money(cost)})")
    lines = "\n".join(f"- {item}" for item in ran)
    headline = (
        "**The action ran, but this turn failed before it could answer**"
        if progress.actions
        else "**This turn failed before it could answer**; no AltPay action ran"
    )
    return (
        f"{headline} ({type(error).__name__}). Here is what happened:\n{lines}\n\n"
        "Nothing will run again for this message. Check the account's activity before asking for anything else."
    )


class _AlreadyStored(Exception):
    """The turn's two transcript rows were written before the failure: nothing more to store."""


def failed_after_effect_response(progress: TurnProgress, error: BaseException) -> dict[str, Any]:
    """The answer to a turn that failed after an effect: what ran, what was billed, as a valid `blocks/1`
    document (ARCH-35). The same body is stored on the receipt and returned to the caller (never a 5xx)."""
    answer = failed_after_effect_answer(progress, error)
    cost = sum(int(c.get("cost_cents") or 0) for c in progress.model_calls)
    document = fallback_turn_blocks(answer=answer, model_cost_cents=cost)
    return {
        "answer": str(document["blocks"][0]["payload"]["text"]),
        "schema": document["schema"],
        "blocks": document["blocks"],
        "actions": list(progress.actions),
        "charts": [],
        "pending_approval": None,
        "model_cost_cents": cost,
        "failed_after_effect": True,
    }


class TurnReceipts:
    """Runs a chat turn under its receipt, or returns the stored answer for a retry."""

    def __init__(self, copilot: CopilotStore, altpay: AltPayClient) -> None:
        self._copilot = copilot
        self._altpay = altpay

    def run(
        self,
        *,
        customer_id: str,
        conversation_id: str,
        client_request_id: str,
        message: str,
        trace_id: str,
        approval_decision: str | None,
        progress: TurnProgress,
        turn: Callable[[], dict[str, Any]],
    ) -> dict[str, Any]:
        receipt = {
            "customer_id": customer_id,
            "conversation_id": conversation_id,
            "client_request_id": client_request_id,
        }
        claim = self._copilot.claim_turn_receipt(**receipt, message_sha256=message_digest(message))
        if claim["status"] in ("done", "failed_after_effect"):
            return self.replayed(customer_id, conversation_id, trace_id, claim["response"])
        try:
            result = turn()
        except BaseException as error:
            self._settle_failed(receipt, progress, error)
            raise
        open_after = result.get("open_approval")
        if approval_decision == "approve" and isinstance(open_after, dict) and open_after.get("state") == "failed":
            # The approval failed and waits for Try again: this request id may run again, and that retry
            # claims the failed draft under the same idempotency key (phase 2B).
            self._copilot.release_turn_receipt(**receipt)
        else:
            self._copilot.complete_turn_receipt(**receipt, response=result)
        return result

    def replayed(self, customer_id: str, conversation_id: str, trace_id: str, stored: dict[str, Any]) -> dict[str, Any]:
        """The stored answer for a retried turn: no model call, no charge, nothing run twice."""
        metrics.inc("chat_turns_total", llm_provider="replay", outcome="ok")
        log_event(_logger, logging.INFO, "chat_turn_replayed", conversation_id=conversation_id)
        open_approval = self._copilot.get_open_approval(customer_id, conversation_id)
        drafted = stored.get("pending_approval")
        return {
            **stored,
            "conversation_id": conversation_id,
            "trace_id": trace_id,
            "customer_id": customer_id,
            # The draft this turn issued, while it is still the open one (an approved draft is not pending).
            "pending_approval": drafted
            if drafted and open_approval and drafted.get("approval_id") == open_approval.get("approval_id")
            else None,
            "open_approval": open_approval,
            "gold_tools_used": [],
            "model_cost_cents": 0,
            "elapsed_ms": 1,
            "stage_timings_ms": {"retrieve_ms": 0.0, "jev_ms": 0.0, "llm_ms": 0.0, "total_ms": 0.0},
            "budget": {k: v for k, v in self._altpay.get_budget().items() if k != "recent_entries"},
            "model_calls": [],
            "budget_degraded": False,
            "okf_sources": [],
            "llm_provider": "replay",
            "jev_routing": None,
            "replayed": True,
        }

    def answer_failed_turn(
        self,
        *,
        customer_id: str,
        conversation_id: str,
        trace_id: str,
        message: str,
        progress: TurnProgress,
        error: BaseException,
        invoice_number: str | None = None,
        origin_tab: str | None = None,
    ) -> dict[str, Any]:
        """A turn failed after an effect (model time billed, an action ran, a draft issued): answer 200 with
        exactly what happened and store the turn, instead of a 5xx that loses it. Every step here is best
        effort: a store or AltPay that is down is logged, never turned into a second failure."""
        metrics.inc("chat_turns_total", llm_provider="failed", outcome="failed_after_effect")
        log_event(
            _logger,
            logging.ERROR,
            "chat_turn_failed_after_effect",
            conversation_id=conversation_id,
            error=type(error).__name__,
            actions=[str(a.get("tool")) for a in progress.actions],
        )
        body = failed_after_effect_response(progress, error)
        try:
            now = progress.now_utc or str(self._altpay.get_clock()["current_utc"])
            if progress.turn_stored:
                raise _AlreadyStored
            if not progress.user_turn_stored:
                self._copilot.append_turn(
                    conversation_id=conversation_id,
                    customer_id=customer_id,
                    role="user",
                    content=message,
                    created_at_utc=now,
                    invoice_number=invoice_number,
                    origin_tab=origin_tab,
                )
            self._copilot.append_turn(
                conversation_id=conversation_id,
                customer_id=customer_id,
                role="assistant",
                content=body["answer"],
                actions=body["actions"],
                blocks={"schema": body["schema"], "blocks": body["blocks"]},
                model_cost_cents=body["model_cost_cents"],
                elapsed_ms=1,
                created_at_utc=now,
            )
        except _AlreadyStored:
            pass
        except Exception as store_error:  # noqa: BLE001 - the answer still reaches the collector
            log_event(
                _logger,
                logging.ERROR,
                "failed_turn_not_stored",
                conversation_id=conversation_id,
                error=type(store_error).__name__,
            )
        open_approval = None
        budget: dict[str, Any] = {}
        try:
            open_approval = self._copilot.get_open_approval(customer_id, conversation_id)
            budget = {k: v for k, v in self._altpay.get_budget().items() if k != "recent_entries"}
        except Exception:  # noqa: BLE001
            pass
        return {
            **body,
            "conversation_id": conversation_id,
            "trace_id": trace_id,
            "customer_id": customer_id,
            "open_approval": open_approval,
            "gold_tools_used": [],
            "elapsed_ms": 1,
            "stage_timings_ms": {"retrieve_ms": 0.0, "jev_ms": 0.0, "llm_ms": 0.0, "total_ms": 0.0},
            "budget": budget,
            "model_calls": list(progress.model_calls),
            "budget_degraded": False,
            "okf_sources": [],
            "llm_provider": "failed",
            "jev_routing": None,
        }

    def _settle_failed(self, receipt: dict[str, str], progress: TurnProgress, error: BaseException) -> None:
        """Before any effect: free the id so a retry runs it. After one (an action ran, an approval
        completed, a draft issued, model time billed): store 'failed_after_effect' with what happened."""
        try:
            if not progress.has_effects:
                self._copilot.release_turn_receipt(**receipt)
                return
            # The caller logs and answers it (answer_failed_turn); the replayed answer is a valid blocks/1 document like every other turn (ARCH-35).
            self._copilot.fail_turn_receipt_after_effect(
                **receipt, response=failed_after_effect_response(progress, error)
            )
        except DomainError:
            log_event(_logger, logging.ERROR, "turn_receipt_settle_failed", conversation_id=receipt["conversation_id"])
