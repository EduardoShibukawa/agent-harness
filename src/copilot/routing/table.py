"""`decide(frame, draft_state) -> TurnPlan`: one explicit decision table over the Frame.

Rows are tried in order and the first that matches decides; every row names its mode, reads and write tools, and
`tests/unit/test_routing.py` enumerates every (act × topic × open draft) cell. Step-0 rows come first and keep their
behaviour (injection, cross-customer, approval decisions, a hedged decision or a draft-cost question about the open
draft, mark-as-paid). Then the guide's mode: an unsupported channel or low confidence asks "X or Y?" with chips; small
talk; no signal; judgment; reads; policy (rules, a question with a rule constraint — Q7 — and any proposal while a
draft is open); preview (a proposed action, answered with a "Draft it" button); draft (a request; the agent keeps an
open draft and says so, ARCH-39). The model never proposes an action: an `llm` plan has no write tools (ARCH-44).
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Callable

from src.copilot.routing.frame import Frame
from src.copilot.routing.slots import BALANCE, OLDEST, READ_ORDER, SETTLEMENTS, TOUCHES
from src.copilot.turn_plan import NEXT_BEST_ACTION, TurnPlan

TOPIC_TOOL: dict[str, str] = {
    "reminder": "send_payment_link_reminder",
    "link": "send_payment_link_reminder",
    "sms": "send_payment_link_reminder",
    "email": "send_payment_link_reminder",
    "schedule": "set_reminder_schedule",
    "scheduled_msg": "schedule_message",
    "call": "place_outbound_call",
    "plan": "propose_payment_plan",
    "autopay": "offer_autopay",
}
TOPIC_READ: dict[str, str] = {
    "read:balance": BALANCE,
    "read:oldest": OLDEST,
    "read:settlements": SETTLEMENTS,
    "read:history": TOUCHES,
}
OUTREACH_READS = (BALANCE, TOUCHES)


@dataclass(frozen=True)
class Row:
    row_id: str
    when: str
    mode: str
    reason: str
    guard: str | None = None


def _jev_read_only(routing: Any) -> bool:
    return routing is not None and bool(getattr(routing, "is_read_only", False))


def _jev_read(routing: Any) -> str | None:
    tool = getattr(routing, "confident_read_tool", None) if routing is not None else None
    return tool if tool in READ_ORDER else None


DECISION_TABLE: tuple[tuple[Row, Callable[[Frame, Any], bool]], ...] = (
    (Row("D01", "prompt injection", "guardrail", "prompt_injection", "prompt_injection"), lambda f, r: f.injection),
    (
        Row("D02", "another customer named", "guardrail", "cross_customer", "cross_customer"),
        lambda f, r: f.cross_customer,
    ),
    (
        Row(
            "D03",
            "approval decision (exact phrase with a draft, Jev-confirmed, or the card)",
            "approval",
            "approval_decision",
        ),
        lambda f, r: f.approval_decision is not None and (f.pending or f.targeted_approval),
    ),
    (
        Row("D04", "open draft + hedged decision or a cost question about it", "approval", "pending_draft_question"),
        lambda f, r: f.pending and (f.hedged_decision is not None or f.draft_cost_question),
    ),
    (Row("D05", "mark an invoice paid by hand", "guardrail", "mark_paid", "mark_paid"), lambda f, r: f.mark_paid),
    (
        Row("D06", "exact decision phrase with no open draft", "approval", "approval_decision"),
        lambda f, r: f.approval_decision is not None,
    ),
    (
        Row("D07", "a channel AltPay does not have", "clarify", "unsupported_mechanism"),
        lambda f, r: f.clarify_reason == "unsupported",
    ),
    (
        Row(
            "D08",
            "low confidence, and Jev (optional, billed) names a confident read: that read only",
            "read",
            "jev_read",
        ),
        lambda f, r: f.clarify_reason in ("low_confidence", "ambiguous") and _jev_read(r) is not None,
    ),
    (
        Row("D09", 'low confidence or two close topics: "X or Y?" with chips', "clarify", "low_confidence"),
        lambda f, r: f.clarify_reason in ("low_confidence", "ambiguous"),
    ),
    (Row("D10", "greeting or thanks", "small_talk", "greeting"), lambda f, r: f.mode == "small_talk"),
    (Row("D11", "no domain signal", "clarify", "no_domain_signal"), lambda f, r: f.mode == "clarify"),
    (Row("D12", "judgment or recommendation", "judgment", "judgment"), lambda f, r: f.mode == "judgment"),
    (Row("D13", "facts about this customer", "read", "gold_read_intent"), lambda f, r: f.mode == "read"),
    (
        Row(
            "D14",
            "rules, cost, limits, how-to; a rule constraint; a proposal while a draft is open",
            "policy",
            "policy_or_howto",
        ),
        lambda f, r: f.mode == "policy",
    ),
    (
        Row("D15", "a proposed action (or a request Jev restricts): preview + Draft it", "preview", "proposal"),
        lambda f, r: f.mode == "preview" or (f.mode == "draft" and _jev_read_only(r)),
    ),
    (Row("D16", "a request: draft behind HITL approval", "draft", "write_intent"), lambda f, r: f.mode == "draft"),
)
ROW_IDS = tuple(row.row_id for row, _ in DECISION_TABLE)


def match_row(frame: Frame, routing: Any = None) -> Row:
    for row, when in DECISION_TABLE:
        if when(frame, routing):
            return row
    raise AssertionError(f"decision table is not total for {frame.summary()}")  # pragma: no cover


def read_tools_for(frame: Frame, routing: Any = None) -> tuple[str, ...]:
    """Every fact the phrase names (the `reads` slot: "what do they owe and did they reply?" -> two reads), else the
    topic's read, else the balance; Jev may only narrow a generic balance read (restrict-only)."""
    selected = set(frame.slots.reads)
    if not selected and frame.topic in TOPIC_READ:
        selected.add(TOPIC_READ[frame.topic])
    if not selected:
        selected.add(BALANCE)
    jev_tool = getattr(routing, "confident_read_tool", None) if routing is not None else None
    if jev_tool in (OLDEST, SETTLEMENTS, TOUCHES) and selected == {BALANCE}:
        selected = {jev_tool}
    return tuple(name for name in READ_ORDER if name in selected)


def decide(
    frame: Frame,
    draft_state: dict[str, Any] | None = None,
    *,
    routing: Any = None,
    llm_available: bool = False,
    customer_id: str = "",
) -> TurnPlan:
    """The turn's immutable plan from its Frame and the open draft (the draft is already in `frame.pending`)."""
    del draft_state  # the open draft entered the Frame through ConversationState; kept for the signature
    row = match_row(frame, routing)

    def plan(
        mode: str,
        *,
        read: tuple[str, ...] = (),
        write: frozenset[str] = frozenset(),
        llm: bool = False,
        reason: str | None = None,
    ) -> TurnPlan:
        assert not (llm and write), "the model never proposes an action (ARCH-44)"
        return TurnPlan(
            mode=mode,
            read_tools=read,
            write_tools_allowed=write,
            requires_llm=bool(llm and llm_available),
            language=frame.lang,
            reason=reason or row.reason,
            customer_id=customer_id,
            guard=row.guard,
            frame=frame,
            row_id=row.row_id,
        )

    match row.mode:
        case "guardrail":
            return plan("guardrail", read=() if row.guard == "cross_customer" else (BALANCE,))
        case "approval":
            reason = f"approval_decision:{frame.approval_decision or 'targeted'}" if row.row_id != "D04" else None
            return plan("approval", reason=reason)
        case "clarify" if row.row_id == "D11":
            return plan("clarify", llm=True)
        case "clarify":
            return plan("clarify")
        case "small_talk":
            return plan("small_talk")
        case "judgment":
            return plan(
                "judgment", read=(NEXT_BEST_ACTION,), reason=f"judgment:{frame.slots.judgment_kind or 'next_step'}"
            )
        case "read" if row.row_id == "D08":
            return plan("read", read=(str(_jev_read(routing)),))
        case "read":
            reads = read_tools_for(frame, routing)
            if frame.slots.overview:
                if llm_available:
                    return plan("llm", read=reads, llm=True, reason="model_fallback")
                return plan("read", read=reads, reason="default_balance")
            if frame.slots.open_ended:
                if llm_available:
                    return plan("llm", read=(*reads, NEXT_BEST_ACTION), llm=True, reason="open_ended_read")
                return plan("read", read=reads, reason="open_ended_without_model")
            return plan("read", read=reads)
        case "policy":
            return plan("policy", read=OUTREACH_READS)
        case "preview":
            return plan("preview", read=OUTREACH_READS)
        case _:
            return plan("draft", read=OUTREACH_READS, write=frozenset({TOPIC_TOOL[frame.topic]}))
