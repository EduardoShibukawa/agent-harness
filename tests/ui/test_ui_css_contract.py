"""Phase 4 CSS contract: class coverage both ways, tokens as the only colour source.

No browser needed.  The UI is plain ES modules: this test reads the real CSS and
JS sources, so a dead selector or an unstyled class fails the build.
"""

from __future__ import annotations

import re
from pathlib import Path

UI = Path(__file__).resolve().parent.parent.parent / "src" / "copilot" / "ui"
CSS_PATH = UI / "css" / "tokens.css"
HTML_PATH = UI / "index.html"
JS_FILES = sorted(UI.glob("js/**/*.js"))

CSS = CSS_PATH.read_text(encoding="utf-8")
HTML = HTML_PATH.read_text(encoding="utf-8")
JS_TEXT = "\n".join(path.read_text(encoding="utf-8") for path in JS_FILES)

CLASS_SELECTOR_RE = re.compile(r"\.([A-Za-z_][\w-]*)")
COLOUR_LITERAL_RE = re.compile(
    r"#[0-9a-fA-F]{3,8}\b|\brgba?\([^)]*\)|\b(?:white|black|silver|gray|grey|red|green|blue|yellow|orange)\b"
)
NAMED_COLOURS = {"white": "#fff", "black": "#000"}
NEUTRAL_KEYWORDS = {"transparent", "currentcolor", "inherit", "initial", "unset"}


def strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.DOTALL)
    return re.sub(r"^\s*//.*$", "", text, flags=re.MULTILINE)


JS_CLEAN = strip_comments(JS_TEXT)
HTML_CLEAN = strip_comments(HTML)


def css_classes() -> set[str]:
    """Class selectors in tokens.css (not pseudo-classes or attribute selectors)."""
    return set(CLASS_SELECTOR_RE.findall(CSS))


def html_classes() -> set[str]:
    found: set[str] = set()
    for match in re.finditer(r'\bclass\s*=\s*"([^"]*)"', HTML_CLEAN):
        found.update(re.findall(r"[A-Za-z_][\w-]*", match.group(1)))
    return found


def _capture_expression(text: str, start: int) -> str:
    """Read a JS expression until a top-level comma/semicolon/closing bracket, skipping strings."""
    out: list[str] = []
    depth = 0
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


def js_classes() -> set[str]:
    """Static class tokens assigned by the UI modules (interpolations are wildcards)."""
    produced: set[str] = set()
    assignments = re.compile(r'(?:"?class"?|className)\s*[:=]|classList\.(?:add|toggle|remove)\(')
    for match in assignments.finditer(JS_CLEAN):
        expression = _capture_expression(JS_CLEAN, match.end())
        # Template literals: only the parts outside ${...} are fixed class names.
        for template in re.findall(r"`([^`]*)`", expression):
            static = re.sub(r"\$\{[^}]*\}", " ", template)
            produced.update(word.rstrip("-") for word in re.findall(r"[A-Za-z_][\w-]*", static))
        # Plain string literals outside templates.
        without_templates = re.sub(r"`[^`]*`", "", expression)
        for first, second in re.findall(r'"([^"]*)"|\'([^\']*)\'', without_templates):
            produced.update(word.rstrip("-") for word in re.findall(r"[A-Za-z_][\w-]*", first or second))
    return produced


def root_tokens() -> dict[str, str]:
    root = re.search(r":root\s*\{(.*?)\n\}", CSS, flags=re.DOTALL)
    assert root, "tokens.css must declare its tokens in :root"
    return dict(re.findall(r"(--[\w-]+)\s*:\s*([^;]+);", root.group(1)))


def test_every_produced_class_has_a_rule() -> None:
    produced = js_classes() | html_classes()
    unstyled = sorted(produced - css_classes())
    assert unstyled == [], f"classes produced by the UI but absent from tokens.css: {unstyled}"


def test_every_css_class_is_reachable() -> None:
    haystack = JS_CLEAN + "\n" + HTML_CLEAN
    dead = []
    for cls in sorted(css_classes()):
        # A dynamic family (`approval-${state}`) is reachable via its prefix; otherwise the full
        # class name must be mentioned in the modules or index.html.
        prefix = cls.rsplit("-", 1)[0] + "-" if "-" in cls else cls
        if cls not in haystack and prefix not in haystack:
            dead.append(cls)
    assert dead == [], f"unreachable CSS selectors (remove them): {dead}"


def test_colours_and_spacing_tokens_have_a_single_source() -> None:
    tokens = root_tokens()
    body = CSS.replace(re.search(r":root\s*\{.*?\n\}", CSS, flags=re.DOTALL).group(0), "")

    # No token may be redefined in a rule or media query.
    assert not re.search(r"(?<!:)\b--[\w-]+\s*:", body), "tokens must be declared only in :root"

    # Every raw colour in a rule must be one of the declared token values (or a neutral keyword).
    declared = {value.strip().lower() for value in tokens.values()}
    declared |= {NAMED_COLOURS.get(value.strip().lower(), value.strip().lower()) for value in tokens.values()}
    # Attribute values ([data-tone="red"]) and var(--red) references are not raw colours.
    declarations = re.sub(r"\[[^\]]*\]", "", body)
    declarations = re.sub(r"var\(--[\w-]+\)", "", declarations)
    raw = set(COLOUR_LITERAL_RE.findall(declarations))
    not_token_backed = sorted(
        colour
        for colour in raw
        if colour.lower() not in NEUTRAL_KEYWORDS
        and colour.lower() not in declared
        and NAMED_COLOURS.get(colour.lower(), colour.lower()) not in declared
    )
    assert not_token_backed == [], f"raw colours outside :root: {not_token_backed}"

    # No dead tokens: every token is referenced by var(--token) in a rule.
    unused = sorted(name for name in tokens if f"var({name})" not in body)
    assert unused == [], f"unused tokens: {unused}"


DATA_UI_SELECTOR_RE = re.compile(r'\[data-ui="([^"]+)"\]')
DATA_TONE_SELECTOR_RE = re.compile(r'\[data-tone="([^"]+)"\]')
DATA_UI_LITERAL_RE = re.compile(r'"data-ui"\s*:\s*"([^"]+)"')
DATA_UI_SETTER_RE = re.compile(r'setAttribute\(\s*"data-ui"\s*,\s*"([^"]+)"')
DATA_UI_ATTR_RE = re.compile(r'\bdata-ui="([^"]+)"')


def css_data_ui_values() -> set[str]:
    return set(DATA_UI_SELECTOR_RE.findall(CSS))


def produced_data_ui_values() -> set[str]:
    """Every `data-ui` the HTML or a module sets statically (object literal or setAttribute)."""
    return (
        set(DATA_UI_LITERAL_RE.findall(JS_CLEAN))
        | set(DATA_UI_SETTER_RE.findall(JS_CLEAN))
        | set(DATA_UI_ATTR_RE.findall(HTML_CLEAN))
    )


def test_data_ui_selectors_and_attributes_are_a_bidirectional_contract() -> None:
    """Act 3 promoted the cross-branch attribute reconciliation to a permanent check.

    Wave 3.1 shipped three parallel UI branches; a selector could exist with no DOM producer
    (`meter[data-tone="emerald"]`) or an attribute could be rendered with no rule. Both directions
    are now enforced: every `[data-ui="…"]` rule has a producer, and every static `data-ui` value
    has a rule in `tokens.css`.
    """
    defined = css_data_ui_values()
    produced = produced_data_ui_values()
    assert defined, "tokens.css declares no [data-ui] selectors"
    assert not (produced - defined), f"data-ui values with no tokens.css rule: {sorted(produced - defined)}"
    haystack = JS_CLEAN + "\n" + HTML_CLEAN
    orphaned = sorted(
        name
        for name in defined
        if not re.search(
            r'"data-ui"\s*:\s*[^,\n]*"' + re.escape(name) + r'"'
            r'|data-ui="' + re.escape(name) + r'"'
            r'|setAttribute\(\s*"data-ui"\s*,\s*"' + re.escape(name) + r'"',
            haystack,
        )
    )
    assert orphaned == [], f"[data-ui] rules with no producer in HTML/JS: {orphaned}"


def test_data_tone_values_are_painted_and_produced() -> None:
    """`data-tone` is the single colour hook: no CSS-only tone may linger (the removed `meter`
    emerald/rose tones) and every painted tone must be produced by a module."""
    painted = set(DATA_TONE_SELECTOR_RE.findall(CSS))
    assert painted == {"good", "warning", "bad", "indigo", "muted"}, sorted(painted)
    haystack = JS_CLEAN + "\n" + HTML_CLEAN
    for tone in sorted(painted):
        assert f'"{tone}"' in haystack, f'data-tone="{tone}" has no producer in HTML/JS'


def test_every_grid_has_shrinkable_columns_so_nothing_widens_a_phone() -> None:
    """UX-26: a grid without explicit `minmax(0, …)` columns sizes its track to the widest child (a long
    money label, a chart row, an email), so at 390 px a card can push past the screen. Every `display: grid`
    rule must declare its columns, every fr track must be `minmax(0, …fr)`, and the vertical stacks
    (`.stack`, `.transcript`) must let their children shrink."""
    import re as _re

    css = (Path(__file__).resolve().parent.parent.parent / "src/copilot/ui/css/tokens.css").read_text(encoding="utf-8")
    offenders = []
    for selector, body in _re.findall(r"([^{}]+)\{([^{}]*)\}", css):
        if "display: grid" not in body:
            continue
        columns = _re.search(r"grid-template-columns:\s*([^;]+);", body)
        if columns is None:
            offenders.append((selector.strip(), "no grid-template-columns"))
            continue
        bare_fr = _re.sub(r"minmax\([^)]*\)", "", columns.group(1))
        if _re.search(r"\d*\.?\d+fr", bare_fr):
            offenders.append((selector.strip(), f"bare fr track: {columns.group(1)}"))
    assert offenders == [], offenders
    assert ".stack > *, .transcript > * { min-width: 0; }" in css
