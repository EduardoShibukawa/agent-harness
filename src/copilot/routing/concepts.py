"""Single bilingual EN/PT concept lexicon for TurnFrame routing (GOV-003 §6.4).

Replaces the legacy 59-regex cascade with one canonical bilingual normalization table:
adding a synonym means adding one word or phrase here, never adding an order-dependent regex.
All matching is strictly word-bounded over normalized tokens.
"""

from __future__ import annotations

import difflib
import re
import unicodedata
from dataclasses import dataclass

from src.copilot.routing.concepts_lexicon import (
    APPROVE_PHRASES,
    HEDGE_PHRASES,
    HEDGE_WORDS,
    PHRASE_CONCEPTS,
    POLICY_TOPIC_PRIORITY,
    REJECT_PHRASES,
    ROUTING_VOCAB,
    TYPED_CONFIRMATION,
    WORD_CONCEPTS,
)

__all__ = [
    "APPROVE_PHRASES",
    "HEDGE_PHRASES",
    "HEDGE_WORDS",
    "PHRASE_CONCEPTS",
    "POLICY_TOPIC_PRIORITY",
    "REJECT_PHRASES",
    "ROUTING_VOCAB",
    "TYPED_CONFIRMATION",
    "WORD_CONCEPTS",
]

# Word tokenizer: ASCII + accented Latin letters, keeping hyphenated words like "auto-pay" intact
# at first pass and also splitting sub-tokens when needed.
_TOKEN_RE = re.compile(r"[a-zà-öø-ÿ0-9_]+(?:-[a-zà-öø-ÿ0-9_]+)*", re.IGNORECASE)
_PLAIN_WORD_RE = re.compile(r"[a-zà-öø-ÿ0-9_]+", re.IGNORECASE)
_TRAILING_PUNCT_RE = re.compile(r"[.!,;:]+$")


def strip_accents(text: str) -> str:
    return "".join(ch for ch in unicodedata.normalize("NFD", text) if unicodedata.category(ch) != "Mn")


def normalize_spaces(text: str) -> str:
    return " ".join((text or "").strip().lower().split())


def clean_decision_text(text: str) -> str:
    return _TRAILING_PUNCT_RE.sub("", normalize_spaces(text))


def _correct_typos(tokens: list[str]) -> list[str]:
    out: list[str] = []
    for word in tokens:
        if len(word) < 5 or word in ROUTING_VOCAB or word in WORD_CONCEPTS:
            out.append(word)
            continue
        close = difflib.get_close_matches(word, ROUTING_VOCAB, n=1, cutoff=0.8)
        out.append(close[0] if close else word)
    return out


# Precompute phrase lookup grouped by word length for fast exact n-gram matching (no regex cascade).
def _split_words(text: str) -> list[str]:
    return [m.group(0) for m in _PLAIN_WORD_RE.finditer(text)]


_PHRASES_BY_LEN: dict[int, dict[tuple[str, ...], str]] = {}
for _phrase, _tag in PHRASE_CONCEPTS:
    _parts = tuple(_split_words(_phrase))
    if _parts:
        _PHRASES_BY_LEN.setdefault(len(_parts), {})[_parts] = _tag
_MAX_PHRASE_LEN = max(_PHRASES_BY_LEN) if _PHRASES_BY_LEN else 1
# The same tables keyed without accents, built once (the first phrase wins, as in the table's order).
_PLAIN_BY_LEN: dict[int, dict[tuple[str, ...], str]] = {}
for _n, _table in _PHRASES_BY_LEN.items():
    for _parts, _tag in _table.items():
        _PLAIN_BY_LEN.setdefault(_n, {}).setdefault(tuple(strip_accents(w) for w in _parts), _tag)


@dataclass(frozen=True)
class NormalizedText:
    """Result of single bilingual EN/PT concept normalization."""

    raw: str
    lower: str
    words: tuple[str, ...]
    corrected_words: tuple[str, ...]
    tokens: tuple[str, ...]  # hyphen-preserving tokens
    concepts: frozenset[str]
    word_concepts: tuple[frozenset[str], ...]
    has_question_mark: bool


def normalize_concepts(message: str) -> NormalizedText:
    """Normalize EN/PT text once into canonical word-bounded concepts."""
    raw = message or ""
    lower = normalize_spaces(raw)
    hyphen_tokens = tuple(m.group(0) for m in _TOKEN_RE.finditer(lower))
    plain_words = tuple(_split_words(lower))
    corrected = tuple(_correct_typos(list(plain_words)))

    concepts: set[str] = set()
    per_word: list[set[str]] = [set() for _ in corrected]

    # 1. Exact hyphenated token matches (e.g., "auto-pay", "e-mail", "opt-out").
    for tok in hyphen_tokens:
        if "-" in tok:
            for tag in WORD_CONCEPTS.get(tok, ()):
                concepts.add(tag)

    # 2. Multi-word phrase matches (longest-first, strictly word-bounded).
    for idx in range(len(corrected)):
        for n in range(min(_MAX_PHRASE_LEN, len(corrected) - idx), 1, -1):
            table = _PHRASES_BY_LEN.get(n)
            if not table:
                continue
            seg = corrected[idx : idx + n]
            tag = table.get(seg)
            if tag is not None:
                concepts.add(tag)
                for k in range(idx, idx + n):
                    per_word[k].add(tag)
            else:
                k_tag = _PLAIN_BY_LEN[n].get(tuple(strip_accents(w) for w in seg))
                if k_tag is not None:
                    concepts.add(k_tag)
                    for k in range(idx, idx + n):
                        per_word[k].add(k_tag)

    # 3. Single-word canonical concept lookup (whole words only; never substrings).
    # Suppress "payment"/"payments" as settlement when part of "payment link"/"payment plan".
    skip_payment_syn_indices: set[int] = set()
    for idx in range(len(corrected) - 1):
        if corrected[idx] in {"payment", "payments"} and corrected[idx + 1] in {"link", "links", "plan", "plans"}:
            skip_payment_syn_indices.add(idx)

    for idx, word in enumerate(corrected):
        tags = WORD_CONCEPTS.get(word) or WORD_CONCEPTS.get(strip_accents(word), ())
        for tag in tags:
            if tag == "FACT:PAYMENT_SYN" and idx in skip_payment_syn_indices:
                continue
            concepts.add(tag)
            per_word[idx].add(tag)

    # Special semantic rules that live on token context (whole-word, never substring):
    # - "reached" WITHOUT "out" -> bank settlement; "reached out" -> touches.
    for idx, word in enumerate(corrected):
        if word == "reached":
            nxt = corrected[idx + 1] if idx + 1 < len(corrected) else ""
            if nxt != "out":
                concepts.add("FACT:SETTLEMENTS")
    # - "schedule" as a verb when not preceded by "reminder" -> MECH:SCHEDULED.
    if "VERB:SCHEDULE_MSG" in concepts and "MECH:REMINDER_SCHEDULE" not in concepts:
        if "MECH:SCHEDULE" not in concepts or any(
            corrected[i] in {"schedule", "agende"}
            and (i == 0 or corrected[i - 1] != "reminder")
            and (i + 1 >= len(corrected) or corrected[i + 1] not in {"of", "for"})
            for i in range(len(corrected))
        ):
            pass
    # - "why ... not / n't / never / late / overdue / behind / still" -> FACT:JUDGMENT_WHY.
    if "CONCEPT:WHY" in concepts and (
        {"not", "t", "never", "late", "overdue", "behind", "still", "não", "nao", "ainda"} & set(corrected)
    ):
        concepts.add("FACT:JUDGMENT_WHY")

    return NormalizedText(
        raw=raw,
        lower=lower,
        words=plain_words,
        corrected_words=corrected,
        tokens=hyphen_tokens,
        concepts=frozenset(concepts),
        word_concepts=tuple(frozenset(s) for s in per_word),
        has_question_mark="?" in raw,
    )
