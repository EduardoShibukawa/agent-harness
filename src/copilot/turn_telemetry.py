"""Per-turn metrics, the structured `chat_turn_completed` log and the optional Langfuse trace."""

from __future__ import annotations

import logging
from dataclasses import dataclass, field
from typing import Any, Callable

from common.tracing import set_span_attributes
from src.config import Settings
from src.copilot.jev import JevRouting
from src.copilot.llm_client import LLMCallResult
from src.observability import get_logger, langfuse_tracer, log_event, metrics

_logger = get_logger("agent")


@dataclass
class TurnRecord:
    """What one finished turn did, as the telemetry needs it."""

    trace_id: str
    customer_id: str
    conversation_id: str
    message: str
    answer: str
    llm_provider: str
    model_cost_cents: int
    elapsed_ms: int
    measured_seconds: float
    retrieve_ms: float
    jev_ms: float
    llm_ms: float
    gold_tools_used: list[str]
    okf_sources: list[str]
    charts: list[dict[str, Any]]
    actions: list[dict[str, Any]]
    pending_approval: dict[str, Any] | None
    hitl_status: str | None
    injection: bool
    other_customer: bool
    routing: JevRouting | None
    llm_calls: list[LLMCallResult] = field(default_factory=list)
    turn_plan: dict[str, Any] | None = None  # the immutable TurnPlan that routed this turn

    @property
    def stage_timings_ms(self) -> dict[str, float]:
        return {
            "retrieve_ms": round(self.retrieve_ms, 2),
            "jev_ms": round(self.jev_ms, 2),
            "llm_ms": round(self.llm_ms, 2),
            "total_ms": round(self.measured_seconds * 1000.0, 2),
        }


def hitl_status(
    pending_approval: dict[str, Any] | None, send_refused: bool, approval_decision: str | None
) -> str | None:
    if pending_approval is not None:
        status: str | None = "staged"
    elif send_refused:
        status = "awaiting_send"
    elif approval_decision in {"approve", "reject"}:
        status = approval_decision
    else:
        status = None
    if status is not None:
        metrics.inc("hitl_decisions_total", decision=status)
    return status


def langfuse_configured(settings: Settings) -> bool:
    return bool(settings.langfuse_public_key and settings.langfuse_secret_key)


def record_turn(
    record: TurnRecord, settings: Settings, gold_tool_outputs: Callable[[list[str]], dict[str, Any]]
) -> None:
    """Metrics + one structured log line + the Langfuse trace (a no-op without Langfuse keys)."""
    if record.injection:
        metrics.inc("guardrail_blocks_total", reason="prompt_injection")
    if record.other_customer:
        metrics.inc("guardrail_blocks_total", reason="cross_customer")
    metrics.inc("chat_turns_total", llm_provider=record.llm_provider, outcome="ok")
    metrics.observe_ms("chat_retrieve_ms", record.retrieve_ms)
    if record.jev_ms > 0:
        metrics.observe_ms("chat_jev_ms", record.jev_ms)
    if record.llm_ms > 0:
        metrics.observe_ms("chat_llm_ms", record.llm_ms)
    metrics.observe_ms("chat_turn_ms", record.measured_seconds * 1000.0)

    is_remote = record.llm_provider.startswith("remote:")
    llm_call = record.llm_calls[-1] if record.llm_calls else None
    llm_usage = llm_call.usage if (is_remote and llm_call) else None
    llm_input = list(llm_call.input) if (llm_call and llm_call.input) else None
    llm_output = llm_call.output if (is_remote and llm_call) else None
    fallback_reason = None if is_remote else (llm_call.error if llm_call else None)
    if llm_output is None and fallback_reason:
        llm_output = {"fallback_reason": fallback_reason, "deterministic_answer": record.answer}
    guardrail_reason = "prompt_injection" if record.injection else ("cross_customer" if record.other_customer else None)
    chart_ids = [c["id"] for c in record.charts]
    # Safe turn attributes on the active span (ADR-006, SPEC-006 §2.2); a no-op without tracing. When
    # the Pi adapter's `agent.run` span is active they land on it; otherwise on the `POST /chat` SERVER
    # span as before. Never the message, the answer or any credential.
    set_span_attributes(
        **{
            "quellbrook.customer_id": record.customer_id,
            "quellbrook.conversation_id": record.conversation_id,
            "quellbrook.turn_mode": (record.turn_plan or {}).get("mode"),
            "quellbrook.llm_provider": record.llm_provider,
            "quellbrook.model_cost_cents": int(record.model_cost_cents),
            "quellbrook.guardrail_reason": guardrail_reason,
            "quellbrook.hitl_status": record.hitl_status,
            "quellbrook.gold_tools_used": list(record.gold_tools_used),
            "quellbrook.elapsed_ms": int(record.elapsed_ms),
        }
    )
    # Approval correlation (WS3b): the draft a turn issued or decided on, wherever the current span is.
    set_span_attributes(**{"quellbrook.approval_id": (record.pending_approval or {}).get("approval_id")})
    log_event(
        _logger,
        logging.INFO,
        "chat_turn_completed",
        llm_provider=record.llm_provider,
        model_cost_cents=record.model_cost_cents,
        elapsed_ms=record.elapsed_ms,
        stage_timings_ms=record.stage_timings_ms,
        gold_tools_used=record.gold_tools_used,
        okf_sources=record.okf_sources,
        hitl_status=record.hitl_status,
        fallback_reason=fallback_reason,
        guardrail_reason=guardrail_reason,
        turn_plan=record.turn_plan,
        chart_ids=chart_ids,
        injection_blocked=record.injection,
        cross_customer_blocked=record.other_customer,
        usage=llm_usage,
    )
    langfuse_tracer.record_chat_turn(
        public_key=settings.langfuse_public_key,
        secret_key=settings.langfuse_secret_key,
        host=settings.langfuse_host,
        trace_id=record.trace_id,
        customer_id=record.customer_id,
        conversation_id=record.conversation_id,
        user_message=record.message,
        answer=record.answer,
        llm_provider=record.llm_provider,
        model_cost_cents=record.model_cost_cents,
        elapsed_ms=record.elapsed_ms,
        stage_timings_ms=record.stage_timings_ms,
        okf_sources=record.okf_sources,
        gold_tools_used=record.gold_tools_used,
        usage=llm_usage,
        llm_input=llm_input,
        llm_output=llm_output,
        jev_summary=record.routing.summary() if record.routing is not None else None,
        hitl_status=record.hitl_status,
        fallback_reason=fallback_reason,
        guardrail_reason=guardrail_reason,
        chart_ids=chart_ids,
        actions_summary=[str(a.get("tool") or "") for a in record.actions],
        # Only a configured tracer gets the tool outputs: without Langfuse keys the read tools are not
        # run a second time for a trace nobody records (ARCH-15).
        gold_tool_outputs=gold_tool_outputs(record.gold_tools_used) if langfuse_configured(settings) else {},
        actions_detail=record.actions,
        pending_approval=record.pending_approval,
    )
