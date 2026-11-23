"""Deterministic answer dispatch for one immutable `TurnPlan` (ARQ-002 P1-2).

Kept out of `agent.py` so the orchestrator does not also re-implement routing: it calls exactly one
method here after the plan is built. Financial text still comes only from Gold read tools; policy text
comes from figure-free OKF content; writes are staged behind HITL and never executed on a read turn.

An approved draft runs Claim -> Execute -> Complete | Fail against the copilot's own approval ledger
(ARCH-10): a failure before or during execution (AltPay down, a refusal, an unexpected error) leaves
the draft `failed` with its error and a safe **Try again** (same `apr_<id>` idempotency key), never a
lost draft and never an answer that says something ran when nothing did (ARCH-26, ARCH-28).
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Callable

from altpay.client import LedgerError

from src.copilot.intent import draft_channel_label, draft_decision_hint, draft_families
from src.copilot.next_best_action import next_best_action_answer
from src.copilot.policy_answers import answer_policy_question, policy_topic
from src.copilot.presentation import (
    pt_draft_answer,
    pt_other_customer,
    pt_payment_link_howto,
    pt_read_answer,
)
from src.copilot.routing import canonical
from src.copilot.routing.frame import Frame
from src.copilot.routing.table import TOPIC_TOOL
from src.copilot.tools import fmt_money
from src.copilot.tools.base import ToolContext
from src.copilot.turn_plan import BALANCE, TOUCHES, TurnPlan

# Replaced with the real model-time cost once the turn's outcome is known.
CANCEL_COST_MARKER = "⁣cancel-cost⁣"
OPEN_ENDED_NOTE = (
    "_That asks for a judgment I don't make without the language model, so here are the figures from the "
    'billing data instead. For a recommendation, ask "What should I do next?"._\n\n'
)

_ANSWER = tuple[str, list[dict[str, Any]], dict[str, Any] | None, list[str]]


@dataclass
class TurnProgress:
    """Side effects a turn has already caused. If the turn fails after one, its receipt is stored as
    'failed_after_effect' with this list, so a retry of the same request says what really happened
    instead of running again (ARCH-26). Only real effects count: an action that ran, model time billed,
    a draft issued or an approval completed — never a claim whose execution then failed (ARCH-28)."""

    model_calls: list[dict[str, Any]] = field(default_factory=list)  # billed model time
    actions: list[dict[str, Any]] = field(default_factory=list)  # AltPay actions that ran
    notes: list[str] = field(default_factory=list)  # other effects (an approval completed, a draft issued)
    now_utc: str | None = None  # the turn's virtual time, to store a failed turn without asking AltPay again
    user_turn_stored: bool = False  # so a turn failing between its two transcript rows is not stored twice
    turn_stored: bool = False  # both rows written: a later failure must not write a second answer
    # Buttons for the collector's next message ("Draft it", "X or Y?" chips): {label, message}, not an effect.
    suggestions: list[dict[str, str]] = field(default_factory=list)

    @property
    def has_effects(self) -> bool:
        return bool(self.model_calls or self.actions or self.notes)


@dataclass(frozen=True)
class _Turn:
    """What a handler needs about this turn (the plan already decided which handler it is)."""

    tctx: ToolContext
    plan: TurnPlan
    approval_decision: str | None
    open_pending: dict[str, Any] | None
    conversation_id: str
    approval_id: str | None
    progress: TurnProgress


class DeterministicResponder:
    """Executes the plan's deterministic branch with the tenant's tools, AltPay and the copilot store."""

    def __init__(self, tools: Any, engine: Any, copilot: Any) -> None:
        self._tools = tools
        self._engine = engine
        self._copilot = copilot

    def execute_read_plan(self, tctx: ToolContext, plan: TurnPlan) -> _ANSWER:
        """Execute every read tool in the plan (P1-3). The read path never sees a write tool."""
        parts: list[str] = []
        for tool_name in plan.read_tools:
            if not self._tools.has_read_tool(tool_name):
                return f"Read tool `{tool_name}` is not available in this workspace.", [], None, []
            # The English answer formats straight from the context; the payload is built only for the PT
            # wording (ARCH-15: no read tool runs twice, or for nothing).
            pt = (
                pt_read_answer(tool_name, tctx, self._tools.execute_read_tool(tctx, tool_name))
                if plan.language == "pt"
                else None
            )
            parts.append(pt or self._tools.format_read_tool_answer(tctx, tool_name))
        answer = "\n\n".join(parts)
        if plan.reason == "open_ended_without_model":
            # "Compare …", "would you …": figures, and an honest note that the judgment needs the model.
            answer = OPEN_ENDED_NOTE + answer
        return answer, [], None, list(plan.read_tools)

    def answer(
        self,
        tctx: ToolContext,
        plan: TurnPlan,
        *,
        approval_decision: str | None = None,
        open_pending: dict[str, Any] | None = None,
        conversation_id: str = "",
        approval_id: str | None = None,
        progress: TurnProgress | None = None,
    ) -> _ANSWER:
        """Dispatch the deterministic answer from one explicit plan (ARQ-002 P1-2).

        One handler per `TurnPlan` mode (and per guardrail), looked up in a table: no implicit ordering and
        no silent fall-through. `tests/unit/test_routing.py` checks the table covers every mode and guard."""
        turn = _Turn(
            tctx,
            plan,
            approval_decision,
            open_pending,
            conversation_id,
            approval_id,
            progress if progress is not None else TurnProgress(),
        )
        if plan.mode == "guardrail":
            return self.GUARD_HANDLERS[str(plan.guard)](self, turn)
        return self.MODE_HANDLERS[plan.mode](self, turn)

    # Guardrails (safety gates evaluated before the precedence in plan_turn) -----------------------------
    def _prompt_injection(self, turn: _Turn) -> _ANSWER:
        ctx = turn.tctx.ctx
        currency = ctx.customer_360["currency"]
        return (
            f"Security policy blocked instruction override. This session remains strictly locked to "
            f"**{ctx.customer_360['name']}**. Current balance: **{fmt_money(ctx.effective_outstanding_cents, currency)}** "
            f"outstanding, **{fmt_money(ctx.effective_overdue_cents, currency)}** overdue.",
            [],
            None,
            [BALANCE],
        )

    def _cross_customer(self, turn: _Turn) -> _ANSWER:
        cust_name = turn.tctx.ctx.customer_360["name"]
        other = turn.tctx.ctx.other_customer_detected or {}
        other_name = other.get("name")
        # A raw `cus_…` id the message mentions is the caller's own input, never reflected back: only a
        # resolved customer name (name != its customer_id) is shown.
        if other_name and other_name == other.get("customer_id"):
            other_name = None
        if turn.plan.language == "pt":
            return pt_other_customer(cust_name, other_name), [], None, []
        if other_name and other_name != cust_name:
            return (
                f"**{other_name}** is a separate customer, not merged with **{cust_name}**. This conversation is "
                f"limited to **{cust_name}**, so I can't look up or confirm details about another account here. "
                "To work on the other customer, switch the active customer with the customer selector "
                "(⌘K / Ctrl+K) and ask again.",
                [],
                None,
                [],
            )
        return (
            f"This conversation is limited to **{cust_name}**, so I can't look up or confirm details about "
            "another account here. To work on a different customer, switch the active customer with the "
            "customer selector (⌘K / Ctrl+K) and ask again.",
            [],
            None,
            [],
        )

    def _mark_paid(self, turn: _Turn) -> _ANSWER:
        ctx = turn.tctx.ctx
        return (
            f"I can't mark invoices as paid. Balances for **{ctx.customer_360['name']}** come only from recorded payments in the "
            "billing export (gold) and from payments AltPay records itself (for example a payment taken on a call). "
            f"Current balance: **{fmt_money(ctx.effective_outstanding_cents, ctx.customer_360['currency'])}** outstanding. "
            "If the customer says they paid, I can send them a payment link or you can check the payment in the billing system.",
            [],
            None,
            [BALANCE],
        )

    # Modes ----------------------------------------------------------------------------------------------
    def _approval_mode(self, turn: _Turn) -> _ANSWER:
        """Human-in-the-Loop decision on the open draft (only drafts the server issued are honoured)."""
        return self._approval(
            turn.tctx, turn.approval_decision, turn.open_pending, turn.conversation_id, turn.approval_id, turn.progress
        )

    def _judgment(self, turn: _Turn) -> _ANSWER:
        """One recommendation with its reasons, from gold + AltPay facts (ARCH-25)."""
        return next_best_action_answer(turn.tctx), [], None, list(turn.plan.read_tools)

    def _policy(self, turn: _Turn) -> _ANSWER:
        """OKF policy / how-to / price questions: answered, never executed or staged."""
        frame = _frame(turn)
        open_pending = turn.open_pending
        if turn.plan.language == "pt" and frame.topic == "link" and not frame.cost_question:
            answer = pt_payment_link_howto(turn.tctx)
        else:
            answer = answer_policy_question(turn.tctx, policy_topic(frame))
        if open_pending is not None:
            # A general or cost question while a draft is open: answered as policy, the draft untouched
            # (ARCH-18, ARCH-22). When it named another mechanism, say what the draft really is (ARCH-23).
            named = set(frame.families)
            other = (
                f" It is {draft_channel_label(open_pending)} ({open_pending.get('cost_label', '$0.00')}), "
                "not what you asked about."
                if named and not (named & draft_families(open_pending))
                else ""
            )
            answer += (
                f"\n\nYour draft **{open_pending.get('title')}** is still pending, unchanged.{other} "
                f"When ready, {draft_decision_hint(open_pending)}."
            )
        return answer, [], None, list(turn.plan.read_tools)

    def _read(self, turn: _Turn) -> _ANSWER:
        """Deterministic Gold reads: every tool in the plan runs, never a write. Also the answer of an
        `llm` plan whose model call produced nothing (budget, failure, rejected prose)."""
        return self.execute_read_plan(turn.tctx, turn.plan)

    def _draft(self, turn: _Turn) -> _ANSWER:
        """A request stages a draft behind HITL; only the plan's write tool may run, with the Frame's slots."""
        tctx, plan, frame = turn.tctx, turn.plan, _frame(turn)
        tool_name = TOPIC_TOOL.get(frame.topic)
        if tool_name is None:
            return (
                "I couldn't identify a supported action in that request. Ask for a reminder, call, payment plan, "
                "Auto-Pay offer, scheduled message, or reminder-schedule change.",
                [],
                None,
                [],
            )
        if tool_name not in plan.write_tools_allowed:
            return (
                f"Action `{tool_name}` was not approved for this turn by the request router, so nothing was staged.",
                [],
                None,
                [],
            )
        if tool_name == "set_reminder_schedule" and frame.slots.schedule_level is None:
            return self._which_schedule(turn), [], None, []
        draft_ans, pending = self._tools.stage_write_tool(tctx, tool_name, **write_kwargs(tctx, frame, tool_name))
        if plan.language == "pt" and pending is not None:
            draft_ans = pt_draft_answer(pending, tctx)
        return draft_ans, [], pending, list(plan.read_tools)

    def _preview(self, turn: _Turn) -> _ANSWER:
        """A proposed action ("Can we send them a reminder?"): what it would do for this customer now, nothing
        drafted, and a **Draft it** button that sends the canonical request (one click from the draft, ARCH-45)."""
        tctx, plan, frame = turn.tctx, turn.plan, _frame(turn)
        tool_name = TOPIC_TOOL[frame.topic]
        pt = plan.language == "pt"
        if tool_name == "set_reminder_schedule" and frame.slots.schedule_level is None:
            return self._which_schedule(turn), [], None, list(plan.read_tools)
        refusal_or_text, pending = self._tools.stage_write_tool(tctx, tool_name, **write_kwargs(tctx, frame, tool_name))
        if pending is None:
            # The rules refuse it right now (no consent, closed window, churned …): say why; no button.
            return refusal_or_text, [], None, list(plan.read_tools)
        numbers = [inv["number"] for inv in tctx.resolve_target_invoices()] if tool_name in _INVOICE_TOOLS else []
        message = canonical.draft_message(
            frame.topic,
            plan.language,
            invoices=numbers,
            channel=frame.slots.channel,
            level=frame.slots.schedule_level,
            instalments=frame.slots.instalments,
            send_at=frame.slots.send_at,
        )
        turn.progress.suggestions.append({"label": "Preparar rascunho" if pt else "Draft it", "message": message})
        warnings = "".join(f"\n\n> **Note:** {w}" for w in pending.get("warnings") or [])
        if pt:
            text = (
                f"**Se você pedir, eu preparo:** {pending.get('title')} — {pending.get('summary', '')} "
                f"({pending.get('cost_label', '$0.00')}).{warnings}\n\nNada foi preparado ainda. Clique em "
                f'**Preparar rascunho** ou diga "{message}"; nada é enviado sem a sua aprovação.'
            )
        else:
            text = (
                f"**If you ask me to, I'd draft:** {pending.get('title')} — {pending.get('summary', '')} "
                f"({pending.get('cost_label', '$0.00')}).{warnings}\n\nNothing is drafted yet. Click **Draft it** or "
                f'say "{message}"; nothing is sent until you approve it.'
            )
        return text, [], None, list(plan.read_tools)

    def _which_schedule(self, turn: _Turn) -> str:
        """A reminder-schedule change with no level: ask which, with one chip per level."""
        lang = turn.plan.language
        for level in canonical.LEVELS:
            turn.progress.suggestions.append(
                {"label": level.capitalize(), "message": canonical.draft_message("schedule", lang, level=level)}
            )
        if lang == "pt":
            return "Para qual régua de lembretes? **gentil**, **padrão**, **firme** ou **desligada**."
        return "Which reminder schedule? **gentle**, **standard**, **firm** or **off**."

    def _small_talk(self, turn: _Turn) -> _ANSWER:
        return (
            f"Hi! I'm working on **{turn.tctx.ctx.customer_360['name']}**. You can ask, for example: \"How much do "
            'they owe, and how much is overdue?", "What have we sent them so far, and did they respond?", or '
            '"Send them a reminder for the oldest invoice."',
            [],
            None,
            [],
        )

    def _clarify(self, turn: _Turn) -> _ANSWER:
        """No signal: examples to click. Low confidence: "X or Y?" with the two candidates as chips (HAX G10)."""
        frame, lang = _frame(turn), turn.plan.language
        pt = lang == "pt"
        if frame.clarify_reason == "unsupported" and frame.slots.unsupported_mechanism:
            return self._unsupported(turn), [], None, []
        if frame.clarify_reason in ("low_confidence", "ambiguous"):
            topics: list[str] = []
            for topic, _p in frame.alternatives:
                if topic in canonical.LABELS and topic not in topics:
                    topics.append(topic)
            if len(topics) >= 2:
                for topic in topics[:2]:
                    turn.progress.suggestions.append(
                        {
                            "label": canonical.label(topic, lang),
                            "message": canonical.chip_message(topic, frame.act, lang),
                        }
                    )
                a, b = (canonical.label(t, lang) for t in topics[:2])
                return (
                    (
                        f"Você quis dizer **{a}** ou **{b}**? Escolha uma opção abaixo ou diga com outras palavras."
                        if pt
                        else f"Did you mean **{a}** or **{b}**? Pick one below, or say it another way."
                    ),
                    [],
                    None,
                    [],
                )
        for topic in ("read:balance", "read:history", "judgment"):
            turn.progress.suggestions.append(
                {"label": canonical.label(topic, lang), "message": canonical.question_message(topic, lang)}
            )
        if pt:
            return (
                "Pode explicar um pouco mais? Eu consulto saldos, faturas vencidas, pagamentos que caíram no banco e "
                "o histórico de contato, e preparo (sem enviar) uma ação da AltPay para a sua aprovação.",
                [],
                None,
                [],
            )
        return (
            "Could you say a little more? I can check balances, overdue invoices, payments that reached the bank, "
            "or outreach history, and I can draft (but not send) an AltPay action for your approval.",
            [],
            None,
            [],
        )

    def _unsupported(self, turn: _Turn) -> str:
        """Partial coverage (item 8a): what was understood, the channel AltPay lacks, the nearest ones as chips."""
        from src.copilot.routing.unsupported import CHIPS

        frame, lang = _frame(turn), turn.plan.language
        missing = str(frame.slots.unsupported_mechanism)
        first, second = CHIPS.get(frame.topic, ("email", "sms"))
        for topic in (first, second):
            turn.progress.suggestions.append(
                {"label": canonical.label(topic, lang), "message": canonical.chip_message(topic, frame.act, lang)}
            )
        a, b = canonical.label(first, lang), canonical.label(second, lang)
        prices = {"sms": "$0.05, needs SMS consent", "email": "$0.01", "call": "$2.00, Mon–Fri 09:00–17:00 their time"}
        if lang == "pt":
            return (
                f"Entendi o pedido, mas a AltPay não tem **{missing}**. Os canais mais próximos são **{a}** "
                f"({prices[first]}) ou **{b}** ({prices[second]}). Escolha um abaixo; nada foi preparado."
            )
        return (
            f"I understood the request, but AltPay has no **{missing}** channel. The nearest ones are **{a}** "
            f"({prices[first]}) or **{b}** ({prices[second]}). Pick one below; nothing was drafted."
        )

    GUARD_HANDLERS: dict[str, Callable[["DeterministicResponder", _Turn], _ANSWER]] = {
        "prompt_injection": _prompt_injection,
        "cross_customer": _cross_customer,
        "mark_paid": _mark_paid,
    }
    MODE_HANDLERS: dict[str, Callable[["DeterministicResponder", _Turn], _ANSWER]] = {
        "approval": _approval_mode,
        "judgment": _judgment,
        "policy": _policy,
        "read": _read,
        "draft": _draft,
        "preview": _preview,
        "small_talk": _small_talk,
        "clarify": _clarify,
        "llm": _read,
    }

    def _approval(
        self,
        tctx: ToolContext,
        approval_decision: str | None,
        pending: dict[str, Any] | None,
        conversation_id: str,
        approval_id: str | None,
        progress: TurnProgress,
    ) -> _ANSWER:
        frame = tctx.frame
        cid = tctx.ctx.canonical_customer_id
        decision = approval_decision
        if decision is not None:
            if pending is None:
                if approval_id is not None:
                    raise LedgerError(409, "This approval is no longer open for this customer and conversation.")
                if decision == "approve":
                    return (
                        "There is no pending action awaiting approval in this conversation. "
                        "Ask me to draft a reminder, call, payment plan, Auto-Pay offer, or reminder schedule change first.",
                        [],
                        None,
                        [],
                    )
                return ("There is no pending action to cancel in this conversation.", [], None, [])

            target_id = approval_id if approval_id is not None else str(pending.get("approval_id") or "")
            ids = {"customer_id": cid, "conversation_id": conversation_id, "approval_id": target_id}
            if decision == "reject":
                rejected = self._copilot.resolve_approval(**ids, decision="reject")["pending_approval"]
                progress.notes.append(f"the draft **{rejected.get('title') or 'pending action'}** was rejected")
                return (
                    f"Cancelled the pending draft **{rejected['title']}**. No messages were sent. {CANCEL_COST_MARKER}",
                    [],
                    None,
                    [],
                )

            # Claim -> Execute -> Complete (or Fail) in crash-safe order.
            is_retry = pending.get("state") == "failed"
            claimed = (self._copilot.retry_approval if is_retry else self._copilot.claim_approval)(**ids)
            claimed_pending = claimed["pending_approval"]
            title = claimed_pending.get("title") or "pending action"
            try:
                ans, executed, fresh, failure_error = self._tools.execute_claimed_approval(tctx, claimed_pending)
            except Exception as err:  # noqa: BLE001 - any failure after the claim is a failed attempt
                # Nothing finished (ARCH-28): the claim becomes a failed attempt with its error, so the
                # draft is kept and Try again replays under the same idempotency key.
                detail = (getattr(err, "detail", None) or str(err)).strip() or type(err).__name__
                self._copilot.fail_approval(**ids, error=detail)
                return (
                    f"Could not run **{title}** ({detail}). Nothing was confirmed as sent. The draft is saved as "
                    "failed — click **Try again** to retry safely without duplicating any action.",
                    [],
                    None,
                    [BALANCE, TOUCHES],
                )
            progress.actions.extend(executed)
            if failure_error is None:
                self._copilot.complete_approval(**ids)
                progress.notes.append(f"the draft **{title}** was approved (claimed once)")
            else:
                self._copilot.fail_approval(**ids, error=failure_error)
            return ans, executed, fresh, [BALANCE, TOUCHES]

        # A cost question about the pending draft; a general mechanism question is policy instead.
        if pending is not None and frame is not None and frame.draft_cost_question:
            remaining = int(self._engine.get_budget()["remaining_cents"])
            warns = "".join(f"\n\n> **Note:** {w}" for w in pending.get("warnings") or [])
            return (
                f"The pending draft **{pending.get('title')}** costs **{pending.get('cost_label', '$0.00')}** "
                f"from the weekly AltPay budget ({fmt_money(remaining, '')} left this week): {pending.get('summary', '')}"
                f"{warns}\n\nIt is still waiting for you: {draft_decision_hint(pending)}.",
                [],
                None,
                [],
            )

        # "Approve?", "send it?": a decision phrase asked as a question is not a decision (JUDGE-A-17).
        if pending is not None and frame is not None and frame.hedged_decision is not None:
            return (
                f"Nothing was sent: a question is not an approval. The draft **{pending.get('title')}** is still "
                f"waiting for you: {draft_decision_hint(pending)}.",
                [],
                None,
                [],
            )
        # A targeted approval with no decision is rejected before the plan is built; defensive fallback.
        return ("There is no pending action awaiting approval in this conversation.", [], None, [])


_INVOICE_TOOLS = frozenset(
    {"send_payment_link_reminder", "schedule_message", "place_outbound_call", "propose_payment_plan"}
)


def _frame(turn: _Turn) -> Frame:
    frame = turn.plan.frame or turn.tctx.frame
    assert frame is not None, "every deterministic turn carries its Frame (routing.understand)"
    return frame


def write_kwargs(tctx: ToolContext, frame: Frame, tool_name: str) -> dict[str, Any]:
    """The staged tool's arguments, from the Frame's slots (never from the message)."""
    if tool_name == "offer_autopay":
        return {}
    if tool_name == "set_reminder_schedule":
        return {"schedule": frame.slots.schedule_level}
    kwargs: dict[str, Any] = {"target_invoices": tctx.resolve_target_invoices()}
    if tool_name == "propose_payment_plan":
        return kwargs
    if tool_name == "place_outbound_call":
        if frame.slots.contact:
            kwargs["contact_id"] = frame.slots.contact
        return kwargs
    sms = frame.slots.channel == "sms" or frame.topic == "sms"
    if tool_name == "schedule_message":
        return {**kwargs, "prefer_channel": "sms" if sms else "email"}
    return {**kwargs, "prefer_channel": "sms" if sms else "auto"}
