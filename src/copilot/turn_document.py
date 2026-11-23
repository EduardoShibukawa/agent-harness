"""The turn's one `blocks/1` document: prose, charts, a bounded table, the draft card and the receipt.

Built after the answer (and any side effect), so it never refuses a turn (ARCH-31): the prose is
sanitised and bounded by `build_turn_blocks`, and a document that still fails validation is replaced by
`fallback_turn_blocks` and logged."""

from __future__ import annotations

import logging
from typing import Any

from src.blocks import BlockValidationError, build_turn_blocks, fallback_turn_blocks
from src.copilot.charts import build_chat_charts
from src.copilot.jev import JevRouting
from src.copilot.tools.read_tools import open_invoices_table
from src.copilot.turn_plan import BALANCE, TurnPlan
from src.observability import get_logger, log_event, metrics

_logger = get_logger("agent")


def turn_document(
    *,
    ctx: Any,
    plan: TurnPlan,
    routing: JevRouting | None,
    answer: str,
    gold_tools_used: list[str],
    actions: list[dict[str, Any]],
    pending_approval: dict[str, Any] | None,
    guarded: bool,
    model_cost_cents: int,
    elapsed_ms: int,
    suggestions: list[dict[str, str]] | None = None,
) -> tuple[dict[str, Any], list[dict[str, Any]]]:
    """(the validated document, the chart specs it was built from)."""
    frame = plan.frame
    charts = (
        []
        if guarded
        else build_chat_charts(
            ctx,
            frame.slots.charts if frame is not None else frozenset(),
            gold_tools_used,
            period=frame.slots.period if frame is not None else None,
            skip=(
                pending_approval is not None
                or bool(actions)
                or plan.mode in {"judgment", "policy", "preview", "clarify"}
                or (frame is not None and frame.mode == "policy")
                or (routing is not None and routing.read_tool == "none" and routing.read_tool_confidence >= 0.70)
            ),
        )
    )
    table = open_invoices_table(ctx) if BALANCE in gold_tools_used and not guarded else None
    try:
        # One validated document is the API payload, the stored transcript and the renderer input.
        document = build_turn_blocks(
            answer=answer,
            charts=charts,
            tables=[table] if table else None,
            actions=actions,
            draft=pending_approval,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
            suggestions=suggestions,
        )
    except BlockValidationError as err:
        # Never a 4xx for a turn that may already have acted (ARCH-31): the safe document instead.
        log_event(_logger, logging.WARNING, "turn_blocks_degraded", error=str(err)[:200])
        metrics.inc("turn_blocks_degraded_total")
        document = fallback_turn_blocks(
            answer=answer,
            draft=pending_approval,
            model_cost_cents=model_cost_cents,
            elapsed_ms=elapsed_ms,
        )
    return document, charts
