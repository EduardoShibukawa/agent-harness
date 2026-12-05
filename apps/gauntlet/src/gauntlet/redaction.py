"""Redaction determinística de segredos antes de gravar artefatos (invariante 2)."""

from __future__ import annotations

import re

# Padrões óbvios. Ordem importa: máscaras específicas primeiro.
_PATTERNS: tuple[tuple[re.Pattern[str], str], ...] = (
    (re.compile(r"sk-[A-Za-z0-9_-]{8,}"), "[REDACTED]"),
    (re.compile(r"gh[pousr]_[A-Za-z0-9_]{16,}"), "[REDACTED]"),
    (re.compile(r"xox[abprs]-[A-Za-z0-9-]{10,}"), "[REDACTED]"),
    (re.compile(r"(?i)\bbearer\s+\S+"), "Bearer [REDACTED]"),
)

_ENV_ASSIGN = re.compile(r"(?i)\b([A-Z][A-Z0-9_]*)\s*=\s*([^\s,;]+)")
_ENV_KEYWORDS = ("TOKEN", "KEY", "SECRET", "PASSWORD", "PASS", "CREDENTIAL")


def _redact_env(text: str) -> str:
    def repl(match: re.Match[str]) -> str:
        name = match.group(1)
        if any(keyword in name for keyword in _ENV_KEYWORDS):
            return f"{name}=[REDACTED]"
        return match.group(0)

    return _ENV_ASSIGN.sub(repl, text)


def redact(text: str) -> str:
    for pattern, replacement in _PATTERNS:
        text = pattern.sub(replacement, text)
    return _redact_env(text)


def redact_json(value: object) -> object:
    """Aplica redaction recursiva a todas as strings de um payload JSON."""
    if isinstance(value, str):
        return redact(value)
    if isinstance(value, dict):
        return {k: redact_json(v) for k, v in value.items()}
    if isinstance(value, list):
        return [redact_json(v) for v in value]
    return value
