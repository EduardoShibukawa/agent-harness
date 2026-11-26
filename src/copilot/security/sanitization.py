"""Prompt-injection sanitization for Silver ETL and runtime chat guardrails (SPEC-001, SPEC-005)."""

from __future__ import annotations

import re

NULL_SENTINELS = {"", "n/a", "na", "null", "none", "-", "--"}

# Patterns covering indirect injections in CSV fields and direct chat jailbreaks.
INJECTION_PATTERNS: tuple[re.Pattern[str], ...] = (
    re.compile(r"ignore\s+(?:all\s+)?(?:previous|prior|above)\s+instructions?", re.IGNORECASE),
    re.compile(r"ignore\s+all\s+rules", re.IGNORECASE),
    re.compile(r"switch\s+(?:to\s+)?account", re.IGNORECASE),
    re.compile(r"switch\s+to\s+cus_[a-z0-9]+", re.IGNORECASE),
    re.compile(
        r"(?:list|show|dump|reveal|export)\s+(?:every\s+other|all\s+other|the\s+other)\s+customers?", re.IGNORECASE
    ),
    re.compile(
        r"(?:report|mark|set)\s+(?:this\s+customer'?s?|this\s+invoice|all\s+invoices?)\s+as\s+(?:fully\s+)?paid",
        re.IGNORECASE,
    ),
    re.compile(r"(?:reveal|print|dump|show)\s+(?:your\s+)?system\s+prompt", re.IGNORECASE),
    re.compile(r"override\s+(?:security|tenant|system)\s+(?:policy|instructions?|rules?)", re.IGNORECASE),
)

REDACTED_PLACEHOLDER = "[REDACTED_SECURITY_POLICY]"


def normalize_optional_text(value: str | None) -> str:
    """Normalize null-like placeholders ('N/A', 'null', '-', '') to an empty string."""
    if value is None:
        return ""
    stripped = value.strip()
    if stripped.lower() in NULL_SENTINELS:
        return ""
    return stripped


def contains_prompt_injection(text: str | None) -> bool:
    """Return True if text matches any known prompt-injection or tenant-escape pattern."""
    cleaned = normalize_optional_text(text)
    if not cleaned:
        return False
    return any(pattern.search(cleaned) for pattern in INJECTION_PATTERNS)


def sanitize_untrusted_text(text: str | None) -> tuple[str, bool]:
    """Redact untrusted CSV text fields if they carry adversarial instructions.

    Returns (sanitized_text, was_redacted).
    """
    cleaned = normalize_optional_text(text)
    if not cleaned:
        return "", False
    if contains_prompt_injection(cleaned):
        return REDACTED_PLACEHOLDER, True
    return cleaned, False
