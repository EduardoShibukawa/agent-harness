"""One explicit, immutable turn plan for POST /chat (ARQ-002 P1-2, P1-3, P2-1).

Parse once, decide once: `routing.understand(message, state) -> Frame` reads the message (act from the
surface-form rules, topic from the learned router, token-level slots, step-0 facts), and
`routing.decide(frame, draft) -> TurnPlan` applies one explicit decision table (`routing/table.py`). The plan carries
the Frame, so every handler reads the Frame and never the message. `plan_turn` is the one-call facade.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import TYPE_CHECKING, Any

if TYPE_CHECKING:
    from src.copilot.routing.frame import Frame

BALANCE = "get_gold_customer_balance_and_invoices"
OLDEST = "get_gold_oldest_overdue_invoice"
SETTLEMENTS = "get_gold_bank_settlements"
TOUCHES = "get_customer_contacts_and_touch_history"
NEXT_BEST_ACTION = "get_next_best_action_facts"

_READ_ORDER = (BALANCE, OLDEST, SETTLEMENTS, TOUCHES)

PLAN_MODES = frozenset(
    {"guardrail", "approval", "judgment", "policy", "read", "preview", "draft", "small_talk", "clarify", "llm"}
)
PLAN_GUARDS = frozenset({"prompt_injection", "cross_customer", "mark_paid"})


@dataclass(frozen=True)
class TurnPlan:
    """Immutable routing decision for one chat turn (no model output can change it)."""

    mode: str
    read_tools: tuple[str, ...]
    write_tools_allowed: frozenset[str]
    requires_llm: bool
    language: str
    reason: str
    customer_id: str = ""
    guard: str | None = None
    frame: "Frame | None" = None
    row_id: str = ""

    def __post_init__(self) -> None:
        assert self.mode in PLAN_MODES, self.mode
        assert (self.guard in PLAN_GUARDS) if self.mode == "guardrail" else self.guard is None, (self.mode, self.guard)
        assert not (self.requires_llm and self.write_tools_allowed), "the model never proposes an action (ARCH-44)"
        if self.mode != "draft":
            assert not self.write_tools_allowed, "only a draft plan exposes a write tool (question guardrail)"
        if self.frame is not None and self.frame.act == "question":
            assert self.mode != "draft" and not self.write_tools_allowed, (
                "a question frame never drafts or exposes write tools (GOV-003 §6.4)"
            )

    def summary(self) -> dict[str, Any]:
        """The plan as the response and the `chat_turn_completed` log expose it."""
        out: dict[str, Any] = {
            "mode": self.mode,
            "read_tools": list(self.read_tools),
            "write_tools_allowed": sorted(self.write_tools_allowed),
            "requires_llm": self.requires_llm,
            "language": self.language,
            "reason": self.reason,
        }
        if self.frame is not None:
            out["row"] = self.row_id
            out["frame"] = self.frame.summary()
        return out

    @property
    def is_read_only(self) -> bool:
        """Every mode except draft (and the model's own turn) never exposes or runs a write tool."""
        return self.mode in {"guardrail", "approval", "judgment", "policy", "read", "preview", "small_talk", "clarify"}


def _customer_id(customer: Any) -> str:
    if isinstance(customer, str):
        return customer
    if isinstance(customer, dict):
        return str(customer.get("customer_id") or customer.get("canonical_customer_id") or "")
    return str(getattr(customer, "canonical_customer_id", "") or getattr(customer, "customer_id", "") or "")


def conversation_state(
    *,
    pending_draft: dict[str, Any] | None = None,
    context: Any = None,
    history: list[dict[str, Any]] | None = None,
    approval_decision: str | None = None,
    targeted_approval: bool = False,
    injection: bool = False,
    cross_customer: bool = False,
):
    """The ConversationState of a turn: the ledger's open draft, this customer's contacts, and the invoices the
    previous turn named (read from the stored turns, never from this turn's text)."""
    from src.copilot.routing.frame import ConversationState

    open_invoices = list(getattr(context, "open_invoices", None) or [])
    previous: list[str] = []
    for turn in reversed((history or [])[-4:]):
        content = str(turn.get("content") or "")
        named = [
            str(inv["number"])
            for inv in open_invoices
            if str(inv.get("number", ""))
            and (str(inv["number"]) in content or str(inv.get("invoice_id", "")) in content)
        ]
        if named:
            previous = named[:1]
            break
    contacts = tuple(
        (str(c.get("contact_id") or ""), str(c.get("name") or ""))
        for c in (getattr(context, "contacts", None) or [])
        if c.get("name")
    )
    return ConversationState(
        pending=pending_draft,
        previous_invoices=tuple(previous),
        contacts=contacts,
        approval_decision=approval_decision,
        targeted_approval=targeted_approval,
        injection=injection,
        cross_customer=cross_customer,
    )


def plan_turn(
    message: str,
    context: Any = None,
    pending_draft: dict[str, Any] | None = None,
    customer: Any = None,
    *,
    approval_decision: str | None = None,
    injection: bool = False,
    cross_customer: bool = False,
    routing: Any | None = None,
    llm_available: bool = False,
    targeted_approval: bool = False,
    history: list[dict[str, Any]] | None = None,
) -> TurnPlan:
    """understand() + decide(): the turn's plan from its message and the conversation's state."""
    from src.copilot.routing import decide, understand

    state = conversation_state(
        pending_draft=pending_draft,
        context=context,
        history=history,
        approval_decision=approval_decision,
        targeted_approval=targeted_approval,
        injection=injection or bool(routing is not None and getattr(routing, "injection_suspected", False)),
        cross_customer=cross_customer,
    )
    frame = understand(message, state)
    return decide(
        frame, pending_draft, routing=routing, llm_available=llm_available, customer_id=_customer_id(customer)
    )


def read_tools_for_phrase(message: str, *, routing: Any | None = None, default: bool = True) -> tuple[str, ...]:
    """Which Gold reads a phrase needs (the read row of the decision table); `default=False` -> () without one."""
    from src.copilot.routing import understand
    from src.copilot.routing.table import TOPIC_READ, read_tools_for

    frame = understand(message)
    if not default and not frame.slots.reads and frame.topic not in TOPIC_READ:
        return ()
    return read_tools_for(frame, routing)
