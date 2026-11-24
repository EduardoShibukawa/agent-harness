"""Backwards-compatible shim: the canonical implementation lives in hkit_data.dream.

Existing callers may keep invoking ``uv run python verify_eval.py mine|verify``
until Wave 2 removes this bridge entirely.
"""

from __future__ import annotations

import sys

from hkit_data.dream import (
    append_expected_cases,
    expected_markers,
    main,
    mine_eval_cases,
    project_name,
    resolve_gold_path,
    verify_eval,
)

__all__ = [
    "append_expected_cases",
    "expected_markers",
    "main",
    "mine_eval_cases",
    "project_name",
    "resolve_gold_path",
    "verify_eval",
]


def _legacy_argv(argv: list[str]) -> list[str]:
    """Map the old ``verify --answer-key`` invocation onto ``eval --eval``."""
    if not argv or argv[0] != "verify":
        return argv
    out = ["eval"]
    index = 1
    while index < len(argv):
        if argv[index] == "--answer-key" and index + 1 < len(argv):
            out.extend(["--eval", argv[index + 1]])
            index += 2
        else:
            out.append(argv[index])
            index += 1
    return out


if __name__ == "__main__":
    raise SystemExit(main(_legacy_argv(sys.argv[1:])))
