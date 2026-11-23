"""Step-0 rules: the closed, safety-critical decisions taken before any topic is scored.

Exact approval/rejection phrases, the typed SEND, a decision phrase turned into a question or a condition
("Approve?", "yes, but tomorrow"), a cost question about the open draft, and the manual mark-as-paid refusal. They
stay exact rules over the whole-word concept lexicon (`concepts.py`): a classifier never decides an approval.
Called only from `understand()` and from the request gate in `agent.handle_chat` (a targeted approval needs an
explicit decision before the turn runs).
"""

from __future__ import annotations

from typing import Any

from src.copilot.routing.concepts import (
    APPROVE_PHRASES,
    HEDGE_PHRASES,
    HEDGE_WORDS,
    REJECT_PHRASES,
    TYPED_CONFIRMATION,
    NormalizedText,
    clean_decision_text,
    normalize_concepts,
)

CONCEPT_TO_MECHANISM: dict[str, str] = {
    "MECH:EMAIL": "email",
    "MECH:SMS": "sms",
    "MECH:CALL": "call",
    "MECH:SCHEDULED": "scheduled_message",
    "MECH:LINK": "payment_link",
    "MECH:PLAN": "payment_plan",
    "MECH:AUTOPAY": "autopay",
    "MECH:REMINDER": "reminder",
    "MECH:REMINDER_SCHEDULE": "reminder_schedule",
}
MECH_FAMILIES: dict[str, str] = {
    "email": "email",
    "sms": "sms",
    "call": "call",
    "scheduled_message": "message",
    "payment_link": "link",
    "payment_plan": "plan",
    "autopay": "autopay",
    "reminder": "reminder",
    "reminder_schedule": "reminder",
}


def is_hedged_norm(norm: NormalizedText) -> bool:
    if norm.has_question_mark:
        return True
    if any(w in HEDGE_WORDS for w in norm.words):
        return True
    return any(p in norm.lower for p in HEDGE_PHRASES)


def hedged_decision_norm(norm: NormalizedText) -> str | None:
    """'approve' / 'reject' when a decision phrase leads a question or a condition ("Approve?", "yes, but …")."""
    if not is_hedged_norm(norm):
        return None
    lead = norm.lower
    for sep in (",", "?"):
        if sep in lead:
            lead = lead.split(sep, 1)[0]
    for phrase in HEDGE_PHRASES:
        if phrase in lead:
            lead = lead.split(phrase, 1)[0]
    for w in HEDGE_WORDS:
        marker = f" {w} "
        if marker in f" {lead} ":
            lead = f" {lead} ".split(marker, 1)[0]
    cleaned = clean_decision_text(lead)
    if cleaned in APPROVE_PHRASES or cleaned == TYPED_CONFIRMATION:
        return "approve"
    if cleaned in REJECT_PHRASES:
        return "reject"
    return None


def approval_decision(message: str) -> str | None:
    """'approve', 'reject' or None: only an exact, unhedged decision phrase is a decision."""
    norm = normalize_concepts(message)
    if is_hedged_norm(norm):
        return None
    cleaned = clean_decision_text(norm.lower)
    if not cleaned:
        return None
    if cleaned in APPROVE_PHRASES or cleaned == TYPED_CONFIRMATION:
        return "approve"
    if cleaned in REJECT_PHRASES:
        return "reject"
    return None


def is_typed_send(message: str) -> bool:
    """The exact word SEND (any case): the only approval accepted for a complaint- or churn-causing touch."""
    return is_typed_send_norm(normalize_concepts(message))


def is_typed_send_norm(norm: NormalizedText) -> bool:
    return not is_hedged_norm(norm) and clean_decision_text(norm.lower) == TYPED_CONFIRMATION


def is_hedged(message: str) -> bool:
    """A question or a condition ('yes, but …', 'ok, mas …'): never an approval, whoever classifies it."""
    return is_hedged_norm(normalize_concepts(message))


def mechanisms_named(norm: NormalizedText) -> frozenset[str]:
    return frozenset(mech for tag, mech in CONCEPT_TO_MECHANISM.items() if tag in norm.concepts)


def families_named(norm: NormalizedText) -> frozenset[str]:
    return frozenset(MECH_FAMILIES[m] for m in mechanisms_named(norm))


def is_mark_paid(norm: NormalizedText) -> bool:
    c = norm.concepts
    return "FACT:MARK_PAID" in c or ("VERB:MARK_PAID" in c and "FACT:MARK_PAID_TARGET" in c)


def is_cost_question(norm: NormalizedText) -> bool:
    """A price question ("How much does a call cost?"): answered from the policy or the draft, never drafted."""
    c = norm.concepts
    if not norm.words or "FACT:PAST_SPEND" in c or "FACT:SETTLED_MONEY" in c:
        return False
    has_mech = any(k.startswith("MECH:") for k in c)
    priced_mech = "CONCEPT:HOW_MUCH" in c and has_mech and "FACT:OWED" not in c
    if not ("FACT:COST" in c or priced_mech):
        return False
    return norm.has_question_mark or (bool(norm.words) and "ACT:INTERROGATIVE" in norm.word_concepts[0])


def draft_families(pending: dict[str, Any] | None) -> set[str]:
    """The mechanism families a draft uses: its tool plus the channel it will go out on."""
    if not pending:
        return set()
    params = pending.get("params") or {}
    route = str(params.get("route") or params.get("channel") or "")
    families = {
        "send_payment_link_reminder": {"reminder", "link", "message"},
        "place_outbound_call": {"call"},
        "schedule_message": {"message", "reminder"},
        "propose_payment_plan": {"plan"},
        "offer_autopay": {"autopay"},
        "set_reminder_schedule": {"reminder"},
    }.get(str(pending.get("tool") or ""), set())
    if route in {"email"}:
        families |= {"email"}
    elif route in {"sms", "scheduled_sms"}:
        families |= {"sms"}
    return set(families)


def asks_about_draft_cost(norm: NormalizedText, pending: dict[str, Any] | None) -> bool:
    """A cost question about the open draft ('how much will it cost?', 'yes, but how much?', 'what does this call
    cost?'); a generic mechanism question ('How much does a call cost?') is policy instead."""
    c = norm.concepts
    if pending is None or ("FACT:COST" not in c and "CONCEPT:HOW_MUCH" not in c):
        return False
    words = norm.words
    mechs = mechanisms_named(norm)
    has_definite = any(
        i + 1 < len(words)
        and words[i] in {"this", "that", "the", "esse", "essa", "este", "esta"}
        and any(tag.startswith("MECH:") for tag in norm.word_concepts[i + 1])
        for i in range(len(words))
    )
    if mechs and not has_definite:
        return False
    if has_definite:
        named = {MECH_FAMILIES[m] for m in mechs}
        if named and not (named & draft_families(pending)):
            return False
    return bool(hedged_decision_norm(norm) or "REF:DRAFT" in c or has_definite)
