"""Enforcement de escopo: valida arquivos alterados contra scope.paths/max_files.

Glob compatível com os padrões do config (`**`, `*`, `?`) convertido para regex
via stdlib — sem dependência de pathlib.match (que não suporta `**` recursivo).
"""

from __future__ import annotations

import re
from collections.abc import Iterable
from dataclasses import dataclass

DEFAULT_MAX_FILES = 5


@dataclass(frozen=True)
class ScopeReport:
    """Resultado da checagem de escopo para uma rodada."""

    files: list[str]
    allowed: list[str]
    outside: list[str]
    violation: bool
    reason: str


def _glob_to_regex(pattern: str) -> re.Pattern[str]:
    """Traduz um glob de escopo para regex ancorada."""
    i, out = 0, []
    while i < len(pattern):
        ch = pattern[i]
        if ch == "*":
            if pattern[i : i + 2] == "**":
                i += 2
                if pattern[i : i + 1] == "/":
                    i += 1
                    out.append("(?:.*/)?")
                else:
                    out.append(".*")
                continue
            out.append("[^/]*")
        elif ch == "?":
            out.append("[^/]")
        else:
            out.append(re.escape(ch))
        i += 1
    return re.compile("".join(out) + r"\Z")


def _matches(path: str, patterns: Iterable[str]) -> bool:
    path = path.lstrip("./")
    return any(_glob_to_regex(pattern).match(path) for pattern in patterns)


def check(files: Iterable[str], *, paths: Iterable[str], max_files: int | None) -> ScopeReport:
    """Verifica `files` contra allowlist `paths` e limite `max_files`."""
    unique = sorted({f for f in files if f})
    patterns = list(paths)
    # Allowlist vazia significa "sem restrição de paths" (config padrão).
    outside = [] if not patterns else [f for f in unique if not _matches(f, patterns)]
    limit = int(max_files) if max_files is not None else DEFAULT_MAX_FILES
    reasons: list[str] = []
    if outside:
        reasons.append("files outside scope: " + ", ".join(outside))
    if unique and len(unique) > limit:
        reasons.append(f"too many files: {len(unique)} > {limit}")
    return ScopeReport(
        files=unique,
        allowed=[f for f in unique if f not in outside],
        outside=outside,
        violation=bool(reasons),
        reason="; ".join(reasons),
    )
