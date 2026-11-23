"""Plain-text helpers for the conversation rail: titles and one-line previews (no markup)."""

from __future__ import annotations

import re
import unicodedata

_MARKDOWN_RE = re.compile(r"\*\*|`|^\s*(?:#{1,6}|>|[-*])\s+|(?<![\w])_(?=\S)|(?<=\S)_(?![\w])", re.MULTILINE)


def plain_text(markdown: str | None) -> str:
    """A one-line plain-text preview of an answer: no `**`, backticks, `_italic_`, quotes or bullets."""
    return " ".join(_MARKDOWN_RE.sub("", markdown or "").split())


TITLE_CHARS = 48
PREVIEW_CHARS = 160


def clip_words(text: str, limit: int) -> str:
    """At most `limit` characters, cut at a word boundary with `…` when shortened (UX-22)."""
    if len(text) <= limit:
        return text
    cut = text[: limit - 1]
    space = cut.rfind(" ")
    if space >= limit // 2:
        cut = cut[:space]
    return cut.rstrip(" ,;:.-") + "…"


def conversation_title(first_message: str | None) -> str:
    """The default title: the first user message without markup, clipped at a word to 48 characters."""
    title = " ".join(re.sub(r"[*_`#]", "", first_message or "").split())
    return clip_words(title, TITLE_CHARS) if title and not title.isdecimal() else "Conversation"


def preview_text(markdown: str | None) -> str:
    """The rail's one-line preview of the last message, clipped at a word to 160 characters."""
    return clip_words(plain_text(markdown), PREVIEW_CHARS)


def normalize_conversation_title(title: str) -> str:
    """A collector-chosen title: 1–120 characters after trimming, no control characters."""
    if any(unicodedata.category(char) in {"Cc", "Cs"} for char in title):
        raise ValueError("Title must be text without control characters.")
    title = title.strip()
    if not 1 <= len(title) <= 120:
        raise ValueError("Title must contain 1–120 characters after trimming.")
    return title
