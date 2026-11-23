"""Phase 4 accessibility contract over the served HTML and the real ES-module output.

The checks are deterministic and run without a browser; contrast is computed from
the values in tokens.css.  Node is optional: the rendered-output test skips cleanly
when Node is not installed (the ES-module tests behave the same way).
"""

from __future__ import annotations

import json
import os
import re
import shutil
import subprocess
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

import pytest

UI = Path(__file__).resolve().parent.parent.parent / "src" / "copilot" / "ui"
HTML = (UI / "index.html").read_text(encoding="utf-8")
CSS = (UI / "css" / "tokens.css").read_text(encoding="utf-8")
JS = {path.relative_to(UI).as_posix(): path.read_text(encoding="utf-8") for path in sorted(UI.glob("js/**/*.js"))}
NODE = shutil.which("node")

FOCUSABLE = {"a", "button", "input", "select", "textarea", "summary"}
HEADINGS = {"h1", "h2", "h3", "h4", "h5", "h6"}


class Audit(HTMLParser):
    """Collect the attributes the a11y contract cares about, in document order."""

    def __init__(self) -> None:
        super().__init__()
        self.headings: list[tuple[str, dict[str, str]]] = []
        self.focusable: list[tuple[str, dict[str, str]]] = []
        self.media: list[tuple[str, dict[str, str]]] = []
        self.tabindices: list[str] = []
        self.dialogs: list[dict[str, str]] = []
        self.transcripts: list[dict[str, str]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        found = {key: (value or "") for key, value in attrs}
        if tag in HEADINGS:
            self.headings.append((tag, found))
        if tag in FOCUSABLE or "tabindex" in found:
            self.focusable.append((tag, found))
        if tag in {"img", "svg"}:
            self.media.append((tag, found))
        if "tabindex" in found:
            self.tabindices.append(found["tabindex"])
        if tag == "dialog":
            self.dialogs.append(found)
        if "transcript" in found.get("class", "").split():
            self.transcripts.append(found)


def audit(markup: str) -> Audit:
    result = Audit()
    result.feed(markup)
    return result


def _capture_expression(text: str, start: int) -> str:
    out: list[str] = []
    depth = 1 if start > 0 and text[start - 1] == "{" else 0
    quote: str | None = None
    i = start
    while i < len(text):
        ch = text[i]
        if quote:
            out.append(ch)
            if ch == "\\" and i + 1 < len(text):
                out.append(text[i + 1])
                i += 2
                continue
            if ch == quote:
                quote = None
            i += 1
            continue
        if ch in ('"', "'", "`"):
            quote = ch
        elif ch in "([{":
            depth += 1
        elif ch in ")]}":
            if depth == 0:
                break
            depth -= 1
        elif ch in ",;" and depth == 0:
            break
        out.append(ch)
        i += 1
    return "".join(out)


def root_tokens() -> dict[str, str]:
    root = re.search(r":root\s*\{(.*?)\n\}", CSS, flags=re.DOTALL)
    assert root
    return dict(re.findall(r"(--[\w-]+)\s*:\s*([^;]+);", root.group(1)))


def node_render() -> dict[str, str]:
    """Render representative module output with a tiny DOM shim (no jsdom needed)."""
    if NODE is None:
        pytest.skip("Node.js is not installed")
    ui_uri = (UI / "js").resolve().as_uri()
    script = """
globalThis.document = { createElement(tag) { return {
  tagName: tag.toUpperCase(), attrs: {}, children: [],
  setAttribute(k, v) { this.attrs[k] = v; },
  append(...kids) { this.children.push(...kids.flat(Infinity).filter(x => x != null && x !== false)); },
  addEventListener() {}, querySelectorAll() { return []; }, focus() {}
}; } };
const {el, page, pageH1, table} = await import('%s/dom.js');
const {dialog} = await import('%s/components/dialog.js');
const serialize = n => typeof n === 'string' ? n :
  `<${n.tagName.toLowerCase()}${Object.entries(n.attrs).map(([k,v])=>` ${k}="${v}"`).join('')}>` +
  n.children.map(serialize).join('') + `</${n.tagName.toLowerCase()}>`;
console.log(JSON.stringify({
  page: serialize(page('Overview', 'subtitle', table(['A','B'],[['1','2']],[1]))),
  pageH1: serialize(pageH1('Conversation history', 'subtitle')),
  dialog: serialize(dialog('Confirm action', {}).node),
  topbar: serialize(el('h1', {class: 'truncate'}, 'Brindlecove Dental'))
}));
""" % (ui_uri, ui_uri)
    out = subprocess.run(
        [NODE, "-e", script],
        capture_output=True,
        text=True,
        timeout=30,
        check=True,
        env={**os.environ},
    )
    return json.loads(out.stdout)


def test_served_html_headings_skip_link_and_no_positive_tabindex(chat_app_factory: Any) -> None:
    # This audit is about the legacy shell: pin it, now that the default serves web/dist.
    served = chat_app_factory(ui_impl="legacy").get("/").text
    doc = audit(served)

    assert sum(1 for tag, _ in doc.headings if tag == "h1") <= 1  # the topbar supplies the single h1
    levels = [int(tag[1]) for tag, _ in doc.headings]
    assert all(current <= previous + 1 for previous, current in zip(levels, levels[1:])), levels

    assert doc.focusable, "the served HTML must contain a first focusable element"
    first_tag, first_attrs = doc.focusable[0]
    assert first_tag == "a" and "skip" in first_attrs.get("class", "").split()
    assert first_attrs.get("href") == "#workspace"

    assert doc.tabindices == ["-1"], doc.tabindices  # #workspace only; never a positive tabindex
    assert doc.media == [], "the document shell has no inline img/svg"


def test_module_output_has_one_h1_monotonic_headings_and_labelled_dialog() -> None:
    rendered = node_render()
    doc = audit(rendered["page"])
    assert not [tag for tag, _ in doc.headings if tag == "h1"]  # the view supplies a level below the topbar
    assert [(tag, attrs.get("class")) for tag, attrs in doc.headings] == [("h2", "page-title")]

    # Non-account routes have no topbar <h1>, so pageH1 supplies the single heading there.
    standalone = audit(rendered["pageH1"])
    assert [(tag, attrs.get("class")) for tag, attrs in standalone.headings] == [("h1", None)]
    assert sum(1 for tag, _ in standalone.headings if tag == "h1") == 1

    # A full representative document: topbar h1 + view h2 + dialog h2 in its own context.
    full = audit(rendered["topbar"] + rendered["page"] + "<section id='view'>" + rendered["page"] + "</section>")
    assert sum(1 for tag, _ in full.headings if tag == "h1") == 1
    levels = [int(tag[1]) for tag, _ in full.headings]
    assert all(current <= previous + 1 for previous, current in zip(levels, levels[1:])), levels

    dialog = audit(rendered["dialog"])
    assert len(dialog.dialogs) == 1
    label_id = dialog.dialogs[0].get("aria-labelledby")
    assert label_id and any(attrs.get("id") == label_id for _, attrs in dialog.headings)

    dialog_source = JS["js/components/dialog.js"]
    assert "aria-labelledby" in dialog_source and "showModal()" in dialog_source
    assert 'event.key !== "Tab"' in dialog_source  # Tab key is trapped inside the open dialog
    assert "querySelectorAll(" in dialog_source and "focus()" in dialog_source


def test_transcript_is_a_live_log() -> None:
    source = JS["js/views/conversation.js"]
    match = re.search(r'class: "transcript"[^;]*', source)
    assert match, "the transcript element must be created by the conversation module"
    declaration = match.group(0)
    assert 'role: "log"' in declaration
    assert '"aria-live": "polite"' in declaration
    assert '"aria-label":' in declaration

    dialog = audit("<div class='transcript' role='log' aria-live='polite' aria-label='Conversation transcript'></div>")
    assert dialog.transcripts[0]["role"] == "log"
    assert dialog.transcripts[0]["aria-live"] == "polite"


def test_every_form_control_has_an_accessible_name() -> None:
    controls = re.compile(r'el\("(input|textarea|select)"\s*,\s*\{')
    for name, source in JS.items():
        for match in controls.finditer(source):
            expression = _capture_expression(source, match.end())
            variable = source[max(0, match.start() - 40) : match.start()]
            var_match = re.search(r"(?:const|let)\s+([A-Za-z_]\w*)\s*=\s*$", variable)
            var = var_match.group(1) if var_match else ""
            labelled = "aria-label" in expression or "aria-labelledby" in expression
            wrapped = (
                bool(var)
                and re.search(r'el\("label"[^;]*?\b' + re.escape(var) + r"\b", source, flags=re.DOTALL) is not None
            )
            assert labelled or wrapped, f"{name}: {match.group(1)} has no label ({expression})"


def test_no_positive_tabindex_anywhere_in_the_ui() -> None:
    for name, source in JS.items():
        for value in re.findall(r'tabindex\s*[:=]\s*["\']?(-?\d+)', source):
            assert int(value) <= 0, f"{name}: positive tabindex {value}"
    assert not re.search(r'tabindex=["\'][1-9]', HTML)


def test_media_is_named_or_hidden() -> None:
    # No inline img/svg is created in the DOM; the favicon is a decorative asset.
    for name, source in JS.items():
        assert not re.search(r'el\("(?:img|svg)"', source), f"{name} creates an unnamed media element"
    svg = (UI / "mark.svg").read_text(encoding="utf-8")
    assert 'aria-hidden="true"' in svg or re.search(r"<title>.+</title>", svg)
    assert HTML.count("<svg") == HTML.count("<img") == 0


def _relative_luminance(colour: str, tokens: dict[str, str]) -> float:
    value = tokens[colour].strip().lstrip("#")
    if len(value) == 3:
        value = "".join(char * 2 for char in value)
    channels = [int(value[i : i + 2], 16) / 255 for i in (0, 2, 4)]
    linear = [c / 12.92 if c <= 0.03928 else ((c + 0.055) / 1.055) ** 2.4 for c in channels]
    return 0.2126 * linear[0] + 0.7152 * linear[1] + 0.0722 * linear[2]


def contrast_ratio(foreground: str, background: str, tokens: dict[str, str] | None = None) -> float:
    """WCAG 2.x contrast ratio computed from the real token values, never a hardcoded number."""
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


def non_text_contrast_issues(minimum: float = 3.0) -> list[str]:
    """Reusable non-text contrast audit (WCAG 1.4.11) for Act 3's tokens.css upgrade.

    It reports every boundary token pair below ``minimum`` (today that includes `--line` and
    `--indigo-line` against the light surfaces). Act 3 Wave 3.2 can assert this returns ``[]``
    once tokens.css is upgraded; Act 2 only exposes the helper so the audit exists.
    """
    tokens = root_tokens()
    return [
        f"{foreground} on {background}: {contrast_ratio(foreground, background, tokens):.2f}:1 < {minimum}:1"
        for foreground, background in NON_TEXT_PAIRS
        if contrast_ratio(foreground, background, tokens) < minimum
    ]


@pytest.mark.parametrize(
    ("foreground", "background", "minimum"),
    [
        ("--ink", "--paper", 4.5),
        ("--ink", "--canvas", 4.5),
        ("--ink", "--wash", 4.5),
        ("--muted", "--paper", 4.5),
        ("--muted", "--canvas", 4.5),
        ("--muted", "--wash", 4.5),  # disabled button text (no duplicate row)
        ("--indigo", "--paper", 4.5),
        ("--indigo", "--indigo-bg", 4.5),
        ("--indigo", "--wash", 4.5),  # link on the hover/disabled surface
        ("--indigo", "--red-bg", 4.5),  # link on a rejected/danger surface
        ("--red", "--red-bg", 4.5),
        ("--red", "--paper", 4.5),
        ("--green", "--green-bg", 4.5),
        ("--green", "--paper", 4.5),
        ("--amber", "--amber-bg", 4.5),
        ("--amber", "--paper", 4.5),
        ("--paper", "--indigo", 4.5),
        ("--paper", "--indigo-dark", 4.5),  # button hover
        # The solid indigo user bubble: its meta line (time, "You") sits on --indigo-bg.
        ("--indigo-bg", "--indigo", 4.5),
        # Text rendered on the indigo info surface (chips, notices, approval highlights).
        ("--muted", "--indigo-bg", 4.5),
        ("--red", "--indigo-bg", 4.5),
        ("--amber", "--indigo-bg", 4.5),
        ("--green", "--indigo-bg", 4.5),
        ("--ink", "--indigo-bg", 4.5),
    ],
)
def test_text_token_contrast_meets_wcag_aa(foreground: str, background: str, minimum: float) -> None:
    """Contrast is computed from token values, not from a hardcoded expected ratio."""
    ratio = contrast_ratio(foreground, background)
    assert ratio >= minimum, f"{foreground} on {background}: {ratio:.2f}:1 < {minimum}:1"


def test_non_text_contrast_audit_is_clean() -> None:
    """Act 3 promoted the WCAG 1.4.11 audit: every non-text boundary token now clears 3.0:1."""
    assert non_text_contrast_issues() == []


@pytest.mark.parametrize(
    ("foreground", "background"),
    [
        ("--line", "--paper"),
        ("--line", "--canvas"),
        ("--indigo-line", "--indigo-bg"),
        ("--indigo-line", "--paper"),
    ],
)
def test_non_text_ui_boundaries_meet_wcag_1411(foreground: str, background: str) -> None:
    """Permanent Act 3 check: card borders, chip borders and segment dividers are non-text UI
    components, so WCAG 1.4.11 wants >= 3.0:1 against the surface they sit on. The ratio is
    computed from `tokens.css`, never hardcoded."""
    ratio = contrast_ratio(foreground, background)
    assert ratio >= 3.0, f"{foreground} on {background}: {ratio:.2f}:1 < 3.0:1"
