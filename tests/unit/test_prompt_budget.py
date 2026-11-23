"""Context budget: bounded, deterministic prompt with current turn and draft preserved (P2-3)."""

from __future__ import annotations

from types import SimpleNamespace

from src.copilot.prompt import PromptLimits, build_prompt


def _long_history(n: int = 20) -> list[dict[str, str]]:
    return [{"role": "user" if i % 2 == 0 else "assistant", "content": f"turn {i}: " + "x" * 500} for i in range(n)]


def test_long_history_is_trimmed_deterministically() -> None:
    common = dict(
        system_preamble="You are Quellbrook's assistant. Never invent numbers.",
        facts={
            "runtime_facts": "CLOCK 2031-03-31",
            "gold_read_tools": "BALANCE $3,779.06",
            "okf_policy": "CON-002 rules",
        },
        pending_draft={
            "approval_id": "apr_keep",
            "tool": "send_payment_link_reminder",
            "title": "Reminder",
            "cost_cents": 1,
        },
        history=_long_history(),
        message="What do they owe right now?",
    )
    first = build_prompt(**common)
    second = build_prompt(**common)
    assert first == second
    assert first.messages == second.messages
    assert first.history_turns == 6
    assert "history" in first.trimmed_sections
    assert first.messages[-1] == {"role": "user", "content": "What do they owe right now?"}
    assert "apr_keep" in first.messages[0]["content"]
    assert first.chars <= 12_000
    assert first.estimated_tokens <= 3_000
    # Most recent history turns survive, oldest ones do not.
    assert "turn 19" in str(first.messages)
    assert "turn 0:" not in str(first.messages)


def test_tight_budget_keeps_current_turn_and_draft() -> None:
    limits = PromptLimits(
        max_history_turns=6,
        max_chars=1_200,
        max_estimated_tokens=300,
        max_section_chars=200,
        max_draft_chars=200,
        chars_per_token=4,
    )
    built = build_prompt(
        system_preamble="System rules.",
        facts={
            "runtime_facts": "CLOCK " + "z" * 900,
            "gold_read_tools": "GOLD " + "y" * 900,
            "okf_policy": "CON-002 " + "p" * 900,
        },
        pending_draft={
            "approval_id": "apr_must_survive",
            "tool": "offer_autopay",
            "title": "Auto-Pay",
            "summary": "q" * 800,
        },
        history=_long_history(),
        message="Approve action",
        limits=limits,
    )
    assert built.history_turns == 0
    assert built.messages[-1]["content"] == "Approve action"
    assert "apr_must_survive" in built.messages[0]["content"]
    assert built.chars <= limits.max_chars
    assert built.estimated_tokens <= limits.max_estimated_tokens


def test_limits_are_configurable_from_settings() -> None:
    cfg = SimpleNamespace(
        prompt_max_history_turns=2,
        prompt_max_chars=1_200,
        prompt_max_estimated_tokens=300,
        prompt_max_section_chars=200,
        prompt_max_draft_chars=200,
        prompt_chars_per_token=4,
    )
    limits = PromptLimits.from_settings(cfg)
    assert limits.max_history_turns == 2
    built = build_prompt(
        system_preamble="System rules.",
        facts={"runtime_facts": "CLOCK 2031-03-31"},
        pending_draft=None,
        history=_long_history(),
        message="Hi!",
        limits=limits,
    )
    assert built.history_turns == 2
    assert [m["role"] for m in built.messages][-3:] == ["user", "assistant", "user"]
