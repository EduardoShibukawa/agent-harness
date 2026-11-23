"""WCAG contrast for the React web UI's design tokens (web/src/styles/index.css).

Same audit as ``tests/ui/test_ui_a11y.py`` but against the web tokens, which live in a Tailwind
``@theme`` block under a ``--color-`` prefix. Ratios are computed from the real token values, never
hardcoded, so a future token change that breaks contrast fails this gate.
"""

from __future__ import annotations

import re
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
CSS = ROOT / "web" / "src" / "styles" / "index.css"


def root_tokens() -> dict[str, str]:
    """Read the web ``@theme`` block and normalise ``--color-x`` to the legacy ``--x`` name."""
    css = CSS.read_text(encoding="utf-8")
    block = re.search(r"@theme\s*\{(.*?)\n\}", css, re.DOTALL)
    assert block is not None, "no @theme block found in web/src/styles/index.css"
    tokens: dict[str, str] = {}
    for match in re.finditer(r"(--[\w-]+):\s*([^;]+);", block.group(1)):
        name = match.group(1).replace("--color-", "--")
        tokens[name] = match.group(2).strip()
    assert tokens, "no tokens parsed from the @theme block"
    return tokens


def _relative_luminance(colour: str, tokens: dict[str, str]) -> float:
    value = tokens[colour].strip().lstrip("#")
    if len(value) == 3:
        value = "".join(char * 2 for char in value)
    channels = [int(value[i : i + 2], 16) / 255 for i in (0, 2, 4)]
    linear = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast_ratio(foreground: str, background: str, tokens: dict[str, str] | None = None) -> float:
    resolved = root_tokens() if tokens is None else tokens
    fg = _relative_luminance(foreground, resolved)
    bg = _relative_luminance(background, resolved)
    return (max(fg, bg) + 0.05) / (min(fg, bg) + 0.05)


# Non-text boundaries/icons that WCAG 1.4.11 wants >= 3.0:1 against their surfaces.
NON_TEXT_PAIRS = (
    ("--line", "--paper"),
    ("--line", "--canvas"),
    ("--line", "--wash"),
    ("--indigo-line", "--paper"),
    ("--indigo-line", "--canvas"),
    ("--indigo-line", "--indigo-bg"),
)


TEXT_PAIRS = [
    ("--ink", "--paper", 4.5),
    ("--ink", "--canvas", 4.5),
    ("--ink", "--wash", 4.5),
    ("--muted", "--paper", 4.5),
    ("--muted", "--canvas", 4.5),
    ("--muted", "--wash", 4.5),
    ("--indigo", "--paper", 4.5),
    ("--indigo", "--indigo-bg", 4.5),
    ("--indigo", "--wash", 4.5),
    ("--indigo", "--red-bg", 4.5),
    ("--red", "--red-bg", 4.5),
    ("--red", "--paper", 4.5),
    ("--green", "--green-bg", 4.5),
    ("--green", "--paper", 4.5),
    ("--amber", "--amber-bg", 4.5),
    ("--amber", "--paper", 4.5),
    ("--paper", "--indigo", 4.5),
    ("--paper", "--indigo-dark", 4.5),
    ("--indigo-bg", "--indigo", 4.5),
    ("--muted", "--indigo-bg", 4.5),
    ("--red", "--indigo-bg", 4.5),
    ("--amber", "--indigo-bg", 4.5),
    ("--green", "--indigo-bg", 4.5),
    ("--ink", "--indigo-bg", 4.5),
]


@pytest.mark.parametrize(("foreground", "background", "minimum"), TEXT_PAIRS)
def test_web_text_token_contrast_meets_wcag_aa(foreground: str, background: str, minimum: float) -> None:
    ratio = contrast_ratio(foreground, background)
    assert ratio >= minimum, f"{foreground} on {background}: {ratio:.2f}:1 < {minimum}:1"


def test_web_non_text_contrast_audit_is_clean() -> None:
    tokens = root_tokens()
    problems = [
        f"{fg} on {bg}: {contrast_ratio(fg, bg, tokens):.2f}:1 < 3.0:1"
        for fg, bg in NON_TEXT_PAIRS
        if contrast_ratio(fg, bg, tokens) < 3.0
    ]
    assert problems == [], problems


@pytest.mark.parametrize(("foreground", "background"), NON_TEXT_PAIRS)
def test_web_non_text_boundaries_meet_wcag_1411(foreground: str, background: str) -> None:
    ratio = contrast_ratio(foreground, background)
    assert ratio >= 3.0, f"{foreground} on {background}: {ratio:.2f}:1 < 3.0:1"
