"""Bounded, deterministic prompt construction for the optional remote model (ARQ-002 P2-3).

The remote model is a costed resource. This builder caps history turns and total prompt size, never
uses wall-clock or random data, and always keeps the current collector turn and the pending draft.
Gold/OKF facts are supplied by the caller (the plan decides which Gold tools ran); this module only
bounds their text. Estimated tokens are ``ceil(chars / chars_per_token)`` — a deterministic estimate,
not a provider-specific tokeniser, so the same input always yields the same prompt.
"""

from __future__ import annotations

import json
import math
from dataclasses import dataclass
from typing import Any

from src.config import settings


@dataclass(frozen=True)
class PromptLimits:
    """Configurable context budget (see SPEC-004 section 6)."""

    max_history_turns: int = 6
    max_chars: int = 12_000
    max_estimated_tokens: int = 3_000
    max_section_chars: int = 4_000
    max_draft_chars: int = 1_200
    chars_per_token: int = 4

    @classmethod
    def from_settings(cls, cfg: Any = None) -> "PromptLimits":
        cfg = cfg or settings
        return cls(
            max_history_turns=max(0, int(getattr(cfg, "prompt_max_history_turns", 6))),
            max_chars=max(1_000, int(getattr(cfg, "prompt_max_chars", 12_000))),
            max_estimated_tokens=max(256, int(getattr(cfg, "prompt_max_estimated_tokens", 3_000))),
            max_section_chars=max(200, int(getattr(cfg, "prompt_max_section_chars", 4_000))),
            max_draft_chars=max(200, int(getattr(cfg, "prompt_max_draft_chars", 1_200))),
            chars_per_token=max(1, int(getattr(cfg, "prompt_chars_per_token", 4))),
        )


@dataclass(frozen=True)
class BuiltPrompt:
    """The exact messages sent to the model plus the budget accounting for this turn."""

    messages: tuple[dict[str, str], ...]
    chars: int
    estimated_tokens: int
    history_turns: int
    trimmed_sections: tuple[str, ...]

    def as_list(self) -> list[dict[str, str]]:
        return [dict(m) for m in self.messages]


def _clip(text: str, limit: int) -> tuple[str, bool]:
    if len(text) <= limit:
        return text, False
    marker = "\n…[truncated by context budget]"
    return text[: max(0, limit - len(marker))] + marker, True


def _draft_block(pending_draft: dict[str, Any] | None, limit: int) -> tuple[str | None, bool]:
    if not pending_draft:
        return None, False
    # The identifiers and title always survive; only the long human-readable summary may be clipped.
    essential = {
        "approval_id": pending_draft.get("approval_id"),
        "tool": pending_draft.get("tool"),
        "title": pending_draft.get("title"),
        "cost_cents": pending_draft.get("cost_cents"),
    }
    full = dict(pending_draft)
    full["approval_id"] = essential["approval_id"]
    payload = json.dumps(full, ensure_ascii=False, sort_keys=True, default=str)
    if len(payload) <= limit:
        return "PENDING APPROVAL DRAFT (still waiting, never auto-executed):\n" + payload, False
    summary = str(full.get("summary") or "")
    room = max(0, limit - len(json.dumps(essential, ensure_ascii=False, sort_keys=True, default=str)) - 120)
    short = dict(essential)
    short["summary"] = summary[:room] + ("…" if room < len(summary) else "")
    return (
        "PENDING APPROVAL DRAFT (still waiting, never auto-executed):\n"
        + json.dumps(short, ensure_ascii=False, sort_keys=True, default=str),
        True,
    )


def build_prompt(
    *,
    system_preamble: str,
    facts: dict[str, str],
    pending_draft: dict[str, Any] | None,
    history: list[dict[str, Any]],
    message: str,
    limits: PromptLimits | None = None,
) -> BuiltPrompt:
    """Build one deterministic, bounded prompt. ``message`` is always the final user turn."""
    limits = limits or PromptLimits.from_settings()
    current = str(message or "")
    trimmed: list[str] = []

    turns = [h for h in (history or []) if isinstance(h, dict) and h.get("role") in {"user", "assistant"}]
    kept = turns[-limits.max_history_turns :] if limits.max_history_turns else []
    if len(kept) < len(turns):
        trimmed.append("history")

    sections = dict(facts)
    for name, value in list(sections.items()):
        clipped, was_clipped = _clip(str(value), limits.max_section_chars)
        sections[name] = clipped
        if was_clipped:
            trimmed.append(name)
    draft_text, draft_clipped = _draft_block(pending_draft, limits.max_draft_chars)
    if draft_clipped:
        trimmed.append("pending_draft")

    def size(system: str, hist: list[dict[str, Any]]) -> int:
        return len(system) + sum(len(str(h.get("content") or "")) for h in hist) + len(current)

    while kept:
        system = "\n\n".join([system_preamble, *sections.values(), *([draft_text] if draft_text else [])])
        if size(system, kept) <= limits.max_chars:
            break
        kept.pop(0)
        if "history" not in trimmed:
            trimmed.append("history")

    # If the facts alone exceed the cap, trim the largest non-essential sections in a stable order.
    for name in ("okf_policy", "gold_read_tools", "runtime_facts"):
        system = "\n\n".join([system_preamble, *sections.values(), *([draft_text] if draft_text else [])])
        if size(system, kept) <= limits.max_chars and (
            math.ceil(size(system, kept) / limits.chars_per_token) <= limits.max_estimated_tokens
        ):
            break
        if name in sections and len(sections[name]) > 400:
            sections[name] = "…[truncated by context budget]"
            if name not in trimmed:
                trimmed.append(name)

    system = "\n\n".join([system_preamble, *sections.values(), *([draft_text] if draft_text else [])])
    messages = [{"role": "system", "content": system}]
    messages.extend({"role": h["role"], "content": str(h.get("content") or "")} for h in kept)
    messages.append({"role": "user", "content": current})
    chars = size(system, kept)
    return BuiltPrompt(
        messages=tuple(messages),
        chars=chars,
        estimated_tokens=math.ceil(chars / limits.chars_per_token),
        history_turns=len(kept),
        trimmed_sections=tuple(dict.fromkeys(trimmed)),
    )
