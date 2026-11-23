"""`understand(message, state) -> Frame`: the only place a chat turn's text is read for routing.

One immutable Frame per turn: act (request / ask / question, from the surface-form rules with the
question-guard tie-breakers and a veto by the learned act head), topic (learned TF-IDF + logistic regression,
`engine.py`, or the hand-written lexicon with `TOPIC_ENGINE=lexicon`), the mode from the act × topic table, the
token-level slots, the language, a calibrated confidence and the top-2 alternatives, plus the step-0 facts (exact
approval, hedged decision, draft-cost question, injection, mark-paid). `decide()` (table.py) turns it into the
TurnPlan; handlers read the Frame and never the message.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any, Literal

from src.copilot.routing import slots as S
from src.copilot.routing.concepts import normalize_concepts
from src.copilot.routing.engine import Scores, TopicScorer, load_scorer
from src.copilot.routing.forms import detect_lang, has_rule_constraint, is_question_form, rules_act
from src.copilot.routing.step0 import (
    asks_about_draft_cost,
    families_named,
    hedged_decision_norm,
    is_cost_question,
    is_mark_paid,
    is_typed_send_norm,
    mechanisms_named,
)
from src.copilot.routing.unsupported import unsupported_mechanism

Referent = Literal["open_draft", "other_tenant", "past_activity", "policy_rule", "account_state", "none"]

MECHANISM_TOPICS = frozenset(
    {"reminder", "link", "sms", "email", "schedule", "scheduled_msg", "call", "plan", "autopay"}
)
SEND_TOPICS = frozenset({"reminder", "link", "sms", "email"})  # one tool: send_payment_link_reminder
POLICY_SAME = frozenset({"reminder", "schedule"})  # one policy answer
ACT_TOPICS = MECHANISM_TOPICS | {"policy_misc"}
READ_TOPICS = frozenset(
    {"read:balance", "read:oldest", "read:settlements", "read:history"}
)  # topics where the act decides the mode
STRONG_JUDGMENTS = frozenset({"why_unpaid", "next_step", "concern"})
MODES = ("draft", "preview", "policy", "read", "judgment", "clarify", "small_talk")


@dataclass(frozen=True)
class ConversationState:
    """What the conversation already holds (ledger and stored turns), never extracted from this turn's text."""

    pending: dict[str, Any] | None = None  # the open draft, from the approval ledger
    previous_invoices: tuple[str, ...] = ()  # invoice numbers the previous turn named ("that one", "it", "essa")
    contacts: tuple[tuple[str, str], ...] = ()  # (contact_id, name) of this customer's contacts
    approval_decision: str | None = None  # an exact decision phrase, or one Jev confirmed (never on a hedge)
    targeted_approval: bool = False  # the request named the approval card it decides
    injection: bool = False  # Jev's restrict-only suspicion (the local detector runs inside understand)
    cross_customer: bool = False  # the retriever found another customer's name in the message


@dataclass(frozen=True)
class Frame:
    """Everything a turn's handlers need to know about the message, decided once."""

    text: str  # the message, kept for the model's prompt and the trace (handlers never parse it)
    lang: str
    act: str  # request | ask | question
    topic: str
    mode: str  # the guide's mode (MODES), before the step-0 gates
    confidence: float
    alternatives: tuple[tuple[str, float], ...]
    slots: S.Slots
    clarify_reason: str | None = None  # no_signal | low_confidence | ambiguous | unsupported
    engine: str = "lr"
    # step 0 (closed rules over whole words)
    approval_decision: str | None = None
    targeted_approval: bool = False
    hedged_decision: str | None = None  # "Approve?", "yes, but …" with an open draft
    draft_cost_question: bool = False  # "How much will it cost?" about the open draft
    cost_question: bool = False
    injection: bool = False
    cross_customer: bool = False
    mark_paid: bool = False
    pending: bool = False
    typed_send: bool = False  # the exact word SEND (the only approval of a complaint- or churn-causing draft)
    previous_invoices: tuple[str, ...] = ()  # from ConversationState: what "that one" / "it" / "essa" names
    families: frozenset[str] = frozenset()  # mechanism families named ('call', 'plan', …)
    referent: Referent = "none"  # orthogonal scope adapted from PR #19 TurnFrame (GOV-003 §6.4)
    collisions: tuple[str, ...] = ()  # semantic guard/collision diagnostics for route_audit.py
    evidence: tuple[str, ...] = field(default=())

    def __post_init__(self) -> None:
        # Structural safety invariants (adapted from GOV-003 §6.4 TurnFrame): a question, proposal, or
        # unsupported channel can never carry mode="draft".
        if self.act == "question" and self.mode == "draft":
            raise ValueError("Frame invariant violated: act='question' cannot have mode='draft'")
        if self.act != "request" and self.mode == "draft":
            raise ValueError(f"Frame invariant violated: act={self.act!r} cannot have mode='draft'")
        if self.clarify_reason == "unsupported" and self.mode == "draft":
            raise ValueError("Frame invariant violated: unsupported mechanism cannot have mode='draft'")

    @property
    def is_mechanism(self) -> bool:
        return self.topic in MECHANISM_TOPICS

    def summary(self) -> dict[str, Any]:
        """The frame as the response, the log and `scripts/route_frame.py` expose it."""
        return {
            "act": self.act,
            "topic": self.topic,
            "mode": self.mode,
            "referent": self.referent,
            "lang": self.lang,
            "confidence": round(self.confidence, 4),
            "alternatives": [[t, round(p, 4)] for t, p in self.alternatives],
            "clarify_reason": self.clarify_reason,
            "engine": self.engine,
        }


def equivalent(mode: str, topic: str) -> frozenset[str]:
    """Topics that lead to the same route: the send tool's four topics, and reminder ≡ schedule for policy."""
    if mode in ("draft", "preview") and topic in SEND_TOPICS:
        return SEND_TOPICS
    if mode == "policy" and topic in POLICY_SAME:
        return POLICY_SAME
    if mode == "read" and topic in READ_TOPICS:
        return READ_TOPICS  # the reads themselves come from the `reads` slot (several facts in one question)
    return frozenset({topic})


def guide_mode(act: str, topic: str, pending: bool) -> str:
    """The mode table: mode = f(act, topic, pending)."""
    if topic == "chat":
        return "small_talk"
    if topic == "none":
        return "clarify"
    if topic == "judgment":
        return "judgment"
    if topic.startswith("read:"):
        return "read"
    if topic == "policy_misc":
        return "policy"
    if act == "request":
        return "draft"
    if act == "ask":
        return "policy" if pending else "preview"
    return "policy"


def _argmax(xs) -> int:
    best = 0
    for i in range(1, len(xs)):
        if xs[i] > xs[best]:
            best = i
    return best


def _route(
    scores: Scores, rule_act: str, pending: bool, params: dict
) -> tuple[str, str, str, float, tuple, str | None]:
    """(act, topic, mode, confidence, top-2, clarify reason) from the engine's scores and the rule act.

    Asymmetric safety: a request from the rules also needs the learned act head to say request, else it becomes 'ask'
    (preview). Low confidence (the topic's probability summed over its equivalent topics below conf_min), or a top-2
    margin below delta (relative ambiguity), asks "X or Y?" instead."""
    act = rule_act
    if act == "request" and scores.act_classes is not None and scores.act_probs is not None:
        if scores.act_classes[_argmax(scores.act_probs)] != "request":
            act = "ask"
    pt, tc = scores.topic_probs, scores.topic_classes
    order = sorted(range(len(pt)), key=lambda j: (-pt[j], j))
    topic = tc[order[0]]
    mode = guide_mode(act, topic, pending)
    eq = equivalent(mode, topic)
    conf = sum(pt[tc.index(t)] for t in sorted(eq) if t in tc)
    if topic in MECHANISM_TOPICS:
        conf = min(conf, 0.98)  # the rule act's own confidence
    top2 = tuple((tc[j], float(pt[j])) for j in order[:2])
    reason = None
    second = next((j for j in order[1:] if tc[j] not in eq), None)
    margin = conf - (pt[second] if second is not None else 0.0)
    if mode == "clarify":
        reason = "no_signal"
    elif conf < float(params.get("conf_min", 0.6)):
        reason = "low_confidence"
    elif margin < float(params.get("delta", 0.0)):
        reason = "ambiguous"
    if reason in ("low_confidence", "ambiguous"):
        mode = "clarify"
    return act, topic, mode, conf, top2, reason


def _derive_referent(
    *,
    injection: bool,
    cross_customer: bool,
    pending: bool,
    approval_decision: str | None,
    targeted_approval: bool,
    hedged_decision: str | None,
    draft_cost_question: bool,
    cost_question: bool,
    mark_paid: bool,
    act: str,
    topic: str,
    mode: str,
    slots: S.Slots,
    past_spend: bool,
) -> Referent:
    """Orthogonal turn referent derived purely from already-extracted Frame signals (no second text parse)."""
    if cross_customer:
        return "other_tenant"
    if injection:
        return "none"
    if pending and (
        approval_decision is not None or targeted_approval or hedged_decision is not None or draft_cost_question
    ):
        return "open_draft"
    if mode == "policy" or (act == "question" and topic in MECHANISM_TOPICS) or cost_question or slots.constraint:
        return "policy_rule"
    if (
        topic in ("read:history", "read:settlements")
        or S.TOUCHES in slots.reads
        or S.SETTLEMENTS in slots.reads
        or past_spend
    ):
        return "past_activity"
    if (
        mode in ("read", "judgment", "draft", "preview")
        or mark_paid
        or slots.overview
        or slots.open_ended
        or slots.judgment_kind is not None
    ):
        return "account_state"
    return "none"


def _derive_collisions(
    *,
    rule_act: str,
    act: str,
    topic: str,
    mode: str,
    reason: str | None,
    top2: tuple[tuple[str, float], ...],
    slots: S.Slots,
) -> tuple[str, ...]:
    """Semantic conflict and safety-guard diagnostics for `scripts/route_audit.py` (no extra text parse)."""
    hits: list[str] = []
    if reason == "unsupported" and slots.unsupported_mechanism:
        hits.append(f"unsupported_mechanism:{slots.unsupported_mechanism}")
    if slots.constraint:
        hits.append("rule_constraint_guarded")
    if act == "question" and (slots.mechanisms or topic in MECHANISM_TOPICS):
        hits.append("mechanism_inside_question_guarded")
    if rule_act == "request" and act != "request":
        hits.append(f"act_vetoed_by_lr:{rule_act}->{act}")
    if mode in ("draft", "preview") and slots.reads:
        hits.append(f"write_vs_read:{topic} vs {','.join(slots.reads)}")
    if len(slots.requested_tools) > 1:
        hits.append(f"multi_action_compound:{','.join(slots.requested_tools)}")
    if reason in ("low_confidence", "ambiguous"):
        runner_up = ",".join(f"{t}:{p:.2f}" for t, p in top2)
        hits.append(f"{reason}:{runner_up}")
    return tuple(hits)


def understand(message: str, state: ConversationState | None = None, *, scorer: TopicScorer | None = None) -> Frame:
    """Parse one turn once. Pure and deterministic for a given model.json."""
    from src.config import settings
    from src.copilot.security.sanitization import contains_prompt_injection

    state = state or ConversationState()
    text = message or ""
    scorer = scorer or load_scorer(getattr(settings, "topic_engine", "lr"))
    norm = normalize_concepts(text)
    toks = S.tokens(text)
    pending = state.pending is not None

    rule_act = rules_act(text)
    scores = scorer.score(text)
    act, topic, mode, conf, top2, reason = _route(scores, rule_act, pending, scorer.params)

    kind = S.judgment_kind(norm)
    if kind in STRONG_JUDGMENTS and mode in ("read", "clarify") and reason != "no_signal":
        # "Why are they still overdue?": a strong judgment (why unpaid, what next, how concerned) beats a read
        # topic or a low-confidence guess — the old precedence, now one explicit rule over a concept slot.
        mode, topic, reason = "judgment", "judgment", None

    is_overview = S.overview(toks)
    if is_overview and (
        mode == "read" or reason in ("low_confidence", "ambiguous") or (mode == "judgment" and kind is None)
    ):
        # "Give me the lowdown", "Tell me about this account": an overview is a read of the whole account (the
        # model synthesises it when configured; otherwise the balance read), never "X or Y?".
        mode, reason = "read", None
        if not topic.startswith("read:"):
            topic = "read:balance"

    unsupported = unsupported_mechanism(toks)
    if unsupported is not None:
        # Partial coverage (item 8a): understood the request, but AltPay has no such channel. Never a draft.
        mode, reason, topic = "clarify", "unsupported", unsupported.nearest

    slots = S.Slots(
        invoices=S.invoice_ref(toks),
        channel=S.channel(toks),
        contact=S.contact(toks, state.contacts),
        schedule_level=S.schedule_level(toks, topic),
        instalments=S.instalments(toks),
        send_at=S.send_at(text),
        constraint=is_question_form(text) and has_rule_constraint(text),
        judgment_kind=kind,
        policy_subtopic=S.policy_subtopic(norm),
        reads=S.reads(norm),
        mechanisms=mechanisms_named(norm),
        period=S.period(text),
        charts=S.chart_hints(text),
        unsupported_mechanism=unsupported.name if unsupported is not None else None,
        open_ended="FACT:OPEN_ENDED" in norm.concepts,
        requested_tools=S.requested_tools(norm),
        overview=is_overview,
    )
    hedged = hedged_decision_norm(norm) if pending else None
    draft_cost = asks_about_draft_cost(norm, state.pending)
    cost_q = is_cost_question(norm)
    inj = state.injection or contains_prompt_injection(text)
    mark_paid_flag = is_mark_paid(norm)
    referent = _derive_referent(
        injection=inj,
        cross_customer=state.cross_customer,
        pending=pending,
        approval_decision=state.approval_decision,
        targeted_approval=state.targeted_approval,
        hedged_decision=hedged,
        draft_cost_question=draft_cost,
        cost_question=cost_q,
        mark_paid=mark_paid_flag,
        act=act,
        topic=topic,
        mode=mode,
        slots=slots,
        past_spend="FACT:PAST_SPEND" in norm.concepts,
    )
    collisions = _derive_collisions(
        rule_act=rule_act,
        act=act,
        topic=topic,
        mode=mode,
        reason=reason,
        top2=top2,
        slots=slots,
    )
    ev = [f"rule_act={rule_act}", f"engine={scorer.name}"]
    if rule_act == "request" and act != "request":
        ev.append("act_veto=lr")
    return Frame(
        text=text,
        lang=detect_lang(text),
        act=act,
        topic=topic,
        mode=mode,
        confidence=conf,
        alternatives=top2,
        slots=slots,
        clarify_reason=reason,
        engine=scorer.name,
        approval_decision=state.approval_decision,
        targeted_approval=state.targeted_approval,
        hedged_decision=hedged,
        draft_cost_question=draft_cost,
        cost_question=cost_q,
        injection=inj,
        cross_customer=state.cross_customer,
        mark_paid=mark_paid_flag,
        pending=pending,
        typed_send=is_typed_send_norm(norm),
        previous_invoices=state.previous_invoices,
        families=families_named(norm),
        referent=referent,
        collisions=collisions,
        evidence=tuple(ev),
    )
