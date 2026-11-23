"""UX-29 + C7: collectors never see internal tokens in an answer.

Every phrase of the routing golden (tests/unit/test_routing.py) and the 7 brief questions go through
the deterministic path for Brindlecove Dental, each in its own conversation; the prose must have no
snake_case tokens, no key=value, no Python booleans/None, no internal ids (cus_, inv_, pay_, po_,
apr_, …) and no internal doc heading numbers.
"""

from __future__ import annotations

import re

import pytest

from tests.unit.test_routing import GOLDEN

CUSTOMER = "cus_iufrdrca"
HDRS = {"X-Customer-Id": CUSTOMER}
BRIEF = [
    "What do they owe right now, and how much of it is overdue?",
    "Which invoice is the oldest overdue?",
    "How much of what they paid last month has reached our bank?",
    "What have we sent them so far, and did they respond?",
    "How do I send them a payment link?",
    "Send them a reminder for that oldest one.",
    "And what does BRINDLECOVE Dental Group owe?",
]
PHRASES = list(dict.fromkeys([phrase for phrase, *_ in GOLDEN] + BRIEF))

RAW_TOKENS = {
    "snake_case": re.compile(r"(?<![\w@./:-])[a-z][a-z0-9]*(?:_[a-z0-9]+)+\b(?![\w@])"),
    "key=value": re.compile(r"\b\w+=\S"),
    "python literal": re.compile(r"\b(?:True|False|None)\b"),
    "internal id": re.compile(r"\b(?:cus|inv|pay|po|poi|apr|con|crn|pln|apo|conv)_[a-z0-9]{4,}\b"),
    "doc heading number": re.compile(r"§\s*\d|\b(?:CON|SPEC|ADR|ATR|PRD|DAT)-\d{3}\s*(?:§|#|\d+\.\d)"),
}


def _prose(answer: str) -> str:
    """The visible prose without URLs and e-mail addresses (they legitimately contain such characters)."""
    answer = re.sub(r"https?://\S+", " ", answer)
    return re.sub(r"\S+@\S+", " ", answer)


def raw_tokens(answer: str) -> list[str]:
    prose = _prose(answer)
    return [f"{kind}: {m.group(0)}" for kind, rx in RAW_TOKENS.items() for m in rx.finditer(prose)]


def test_the_detector_finds_the_tokens_ux29_reported() -> None:
    bad = "Nerys (consent=False, ET: open); outcomes `no_answer` or `paid_on_call`; see cus_iufrdrca, CON-002 §3"
    found = raw_tokens(bad)
    assert {f.split(":")[0] for f in found} == set(RAW_TOKENS)
    assert raw_tokens("Email <nerys.umber@brindle_cove.example> or https://x.example/a_b?c=d. _Source: CON-002._") == []


def test_the_phrase_set_is_the_golden_plus_the_brief() -> None:
    assert len(PHRASES) >= 79 and set(BRIEF) <= set(PHRASES)


@pytest.fixture(scope="module")
def answers(tmp_path_factory) -> dict[str, str]:
    from fastapi.testclient import TestClient

    from src.main import create_app
    from tests.conftest import link_shared_gold, make_settings

    storage = tmp_path_factory.mktemp("raw_tokens") / "storage"
    link_shared_gold(storage)
    out: dict[str, str] = {}
    with TestClient(create_app(make_settings(storage), force_reset_oltp=True)) as client:
        for i, phrase in enumerate(PHRASES):
            r = client.post("/chat", headers=HDRS, json={"message": phrase, "conversation_id": f"tok{i}"})
            assert r.status_code == 200, (phrase, r.text[:200])
            out[phrase] = r.json()["answer"]
    return out


def test_no_answer_shows_a_raw_token(answers: dict[str, str]) -> None:
    offenders = {phrase: found for phrase, answer in answers.items() if (found := raw_tokens(answer))}
    assert offenders == {}


def test_source_labels_are_deduplicated_after_translation() -> None:
    """UX-31: two doc ids used to become "Source: AltPay policy, AltPay policy."."""
    from src.copilot.presentation import plain_language

    assert plain_language("_Source: CON-002, SPEC-004._") == "_Source: AltPay policy._"
    assert plain_language("See CON-002, SPEC-004 and ADR-003 here.") == "See AltPay policy here."
    assert plain_language("Fontes: CON-002 e CON-003.") == "Fontes: AltPay policy."
    assert plain_language("CON-002 covers links; CON-003 covers churn.") == (
        "AltPay policy covers links; AltPay policy covers churn."
    )  # separate sentences stay as written


def test_no_answer_repeats_a_source_label(answers: dict[str, str]) -> None:
    repeated = {p: a for p, a in answers.items() if re.search(r"AltPay policy\s*(?:,|and|e)\s*AltPay policy", a)}
    assert repeated == {}
