"""ARCH-37: the prose sanitiser is total and idempotent, and its output always validates.

The ARCH-36 fix removed `<!-- -->` in the same pass that neutralised tags, so `<scr<!---->ipt>` became a
live `<script>` that the last-resort fallback then refused, which surfaced as HTTP 500 after the model
time was billed. These tests attack the fix itself: hand-made tricks, 6 000 generated strings, and the
chat endpoint with a model that returns them.
"""

from __future__ import annotations

import random

import pytest

from src.blocks import (
    _HTML_TAG,
    BLOCK_SCHEMA,
    build_turn_blocks,
    fallback_turn_blocks,
    last_resort_turn_blocks,
    sanitize_prose,
    validate_blocks,
)

CUSTOMER = "cus_iufrdrca"
HDRS = {"X-Customer-Id": CUSTOMER}

TRICKS = [
    "<scr<!---->ipt>alert(1)</script>",
    "<<!-- -->b>hi",
    '<img src=x onerror="a@b">',
    '<img src=x onerror="x@y"> here',
    "<scr<!--<!---->-->ipt>",
    "<<!---->!---->b>",
    "<b<!---->r>line",
    "<a/href=javascript:alert(1)>x</a>",
    "<svg/onload=alert(1)>",
    "<SCRIPT>x</SCRIPT>",
    "<!-- never closed <script>",
    "<<<b>>>",
    "<b​>zero width</b>",
    "＜script＞ fullwidth is text",
    "‹already› neutral",
    "<a\nhref=x>multi-line</a>",
    "<!---->",
    "Write to <nerys@brindlecove.example> about < USD 500 >",
    "<\x00script>",
    "x" * 13_000 + "<b>",
    # ARCH-42: a tag whose name holds an "@" is a tag; only a whole e-mail shape is prose.
    "<x@y onmouseover=alert(1)>hover</x@y>",
    "<img@x src=1 onerror=alert(1)>",
    "<a@b href=javascript:alert(1)>x</a@b>",
    "<<!---->  br>after",
]

_PIECES = [
    "<",
    ">",
    "<!--",
    "-->",
    "!--",
    "--",
    "@",
    "/",
    "=",
    '"',
    "'",
    " ",
    "\n",
    "\t",
    "‹",
    "›",
    "\x00",
    "\x07",
    "b",
    "br",
    "script",
    "scr",
    "ipt",
    "img",
    "a",
    "svg",
    "onerror",
    "src",
    "x",
    "é",
    "​",
    "<br>",
    "<b>",
    "</b>",
    "a@b.c",
    "500",
    "USD",
    "x@y",
    "@",
    "<x@y ",
    "onmouseover=",
    "<a@b.c>",
]


def _generated(n: int, seed: int = 37) -> list[str]:
    rng = random.Random(seed)
    return ["".join(rng.choice(_PIECES) for _ in range(rng.randint(1, 40))) for _ in range(n)]


GENERATED = _generated(6_000)


def _check(text: str) -> None:
    out = sanitize_prose(text)
    assert sanitize_prose(out) == out, (text, out)
    assert not _HTML_TAG.search(out), (text, out)
    validate_blocks(build_turn_blocks(answer=text))
    validate_blocks(fallback_turn_blocks(answer=text, model_cost_cents=50))
    validate_blocks(last_resort_turn_blocks(answer=text, model_cost_cents=50))


@pytest.mark.parametrize("text", TRICKS)
def test_known_tricks_never_leave_a_tag_and_always_validate(text: str) -> None:
    _check(text)


def test_the_reported_strings_are_neutralised_and_addresses_stay_readable() -> None:
    assert sanitize_prose("<scr<!---->ipt>x") == "‹script›x"
    assert sanitize_prose("<<!-- -->b>hi") == "‹b›hi"
    assert sanitize_prose('<img src=x onerror="a@b">') == '‹img src=x onerror="a@b"›'
    assert sanitize_prose("<b<!---->r>line") == "\nline"
    assert sanitize_prose("Email <a@b.c> or < USD 500 >") == "Email <a@b.c> or < USD 500 >"


def test_six_thousand_generated_strings_are_idempotent_and_valid() -> None:
    assert len(GENERATED) >= 5_000 and sum("<!--" in g for g in GENERATED) > 500
    for text in GENERATED:
        _check(text)


def test_the_last_resort_cannot_fail_even_on_garbage() -> None:
    class Hostile:
        def __str__(self) -> str:
            raise RuntimeError("no text")

    for answer, cost in ((Hostile(), "fifty"), (None, None), ("<script>", -5), ("ok", 10**30)):
        doc = last_resort_turn_blocks(answer=answer, model_cost_cents=cost, elapsed_ms=float("nan"))
        assert doc["schema"] == BLOCK_SCHEMA
        validate_blocks(doc)


@pytest.mark.parametrize("prose", TRICKS[:8])
def test_a_model_returning_a_trick_gets_200_a_stored_turn_and_one_charge(chat_app_factory, prose: str) -> None:
    from src.copilot.llm_client import LLMCallResult

    client = chat_app_factory(llm_mode="remote", llm_api_key="test-key")
    client.app.state.collections_agent._llm.complete_with_tools = lambda **_: LLMCallResult(
        output={"content": f"Summary: {prose}"}, elapsed_seconds=0.2
    )
    before = client.get("/altpay/budget").json()["spent_cents"]
    r = client.post(
        "/chat", headers=HDRS, json={"message": "Give me the lowdown on this account.", "conversation_id": "trick"}
    )
    assert r.status_code == 200, r.text
    body = r.json()
    assert not _HTML_TAG.search(body["answer"])
    validate_blocks({"schema": body["schema"], "blocks": body["blocks"]})
    assert body["model_cost_cents"] == 50
    assert client.get("/altpay/budget").json()["spent_cents"] - before == 50  # charged exactly once
    stored = client.get(f"/api/customers/{CUSTOMER}/conversations/trick").json()["messages"]
    assert [m["role"] for m in stored] == ["user", "assistant"]


def test_tags_with_an_at_sign_are_neutralised_and_addresses_kept() -> None:
    assert sanitize_prose("<x@y onmouseover=alert(1)>hover</x@y>") == "‹x@y onmouseover=alert(1)›hover‹/x@y›"
    assert sanitize_prose("<img@x src=1 onerror=alert(1)>") == "‹img@x src=1 onerror=alert(1)›"
    assert sanitize_prose("Write to <nerys@brindlecove.example>") == "Write to <nerys@brindlecove.example>"


@pytest.mark.parametrize(
    "name, text",
    [
        ("nested <b", "<b" * 20_000 + ">" * 20_000),
        ("< then b then >", "<" * 20_000 + "b" + ">" * 20_000),
        ("comment-split", "<scr<!---->" * 8_000 + "ipt>"),
        ("open attributes", "<b x " * 10_000 + ">" * 10_000),
        ("many tags", "<b>x</b>" * 20_000),
        ("hidden line breaks", "<<!---->  br>" * 5_000),
    ],
)
def test_adversarial_nesting_is_linear_idempotent_and_valid(name: str, text: str) -> None:
    """ARCH-42: the fixed point was O(n^2) on nested input (40k characters took 3.35 s). The input is bounded
    and, after a few passes, every remaining opener is neutralised in one linear step."""
    import time

    started = time.perf_counter()
    out = sanitize_prose(text)
    assert time.perf_counter() - started < 0.5, name
    assert sanitize_prose(out) == out and not _HTML_TAG.search(out), name
    validate_blocks(build_turn_blocks(answer=text))
