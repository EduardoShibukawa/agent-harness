"""CSP / supply-chain isolation for the production web bundle (SPEC-005 §8).

Everything the browser actually loads is same-origin. The built ``index.html`` contains no inline
script or inline event handler, and no asset ``src``/``href`` points off-origin. The only absolute
URLs left in the minified JS are non-fetching framework string constants (W3C XML namespaces,
React/React Router error-doc links, a URL-parser base and JSON-Schema ``$schema`` ids); we keep a
documented allowlist for those and fail on any *new* external URL (e.g. an injected CDN).
"""

from __future__ import annotations

import re
from html.parser import HTMLParser
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DIST = ROOT / "web" / "dist"

# These constants never cause a network request: they are XML namespace URIs, error-documentation
# links, a same-origin URL-parser fallback base, and JSON-Schema $schema identifiers. Anything not
# starting with one of these prefixes is a genuine external reference and must fail the gate.
FRAMEWORK_URL_PREFIXES = (
    "http://www.w3.org/",
    "https://react.dev/errors/",
    "https://reactrouter.com/",
    "https://github.com/ungap/",
    "https://json-schema.org/",
    "http://json-schema.org/",
    "http://localhost",
)


class AssetAudit(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.scripts: list[dict[str, str]] = []
        self.references: list[tuple[str, str, str]] = []
        self.inline_handlers: list[tuple[str, str]] = []
        self.script_bodies: list[str] = []
        self._in_script = False
        self._body: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = {key: (value or "") for key, value in attrs}
        if tag == "script":
            self.scripts.append(values)
            self._in_script = True
            self._body = []
        for key, value in values.items():
            if key in {"src", "href"}:
                self.references.append((tag, key, value))
            if key.startswith("on"):
                self.inline_handlers.append((tag, key))

    def handle_data(self, data: str) -> None:
        if self._in_script:
            self._body.append(data)

    def handle_endtag(self, tag: str) -> None:
        if tag == "script" and self._in_script:
            self._in_script = False
            self.script_bodies.append("".join(self._body).strip())


def _index() -> str:
    path = DIST / "index.html"
    assert path.is_file(), "web/dist/index.html is missing (run make web-build)"
    return path.read_text(encoding="utf-8")


def test_index_html_has_no_inline_script_or_inline_handler() -> None:
    doc = AssetAudit()
    doc.feed(_index())
    assert doc.inline_handlers == [], f"inline event handlers: {doc.inline_handlers}"
    assert all(not body for body in doc.script_bodies), f"inline <script> body: {doc.script_bodies}"
    # The single script is the hashed, same-origin ES module emitted by Vite.
    assert len(doc.scripts) == 1, doc.scripts
    script = doc.scripts[0]
    assert script.get("type") == "module", script
    assert script.get("src", "").startswith("/web/assets/"), script


def test_index_html_references_only_same_origin_assets() -> None:
    doc = AssetAudit()
    doc.feed(_index())
    external = [f"<{tag} {attr}={value}>" for tag, attr, value in doc.references if re.match(r"https?://|//", value)]
    assert external == [], f"third-party asset references: {external}"


def test_no_new_external_urls_in_any_dist_file() -> None:
    files = [p for p in DIST.rglob("*") if p.is_file() and p.suffix in {".js", ".css", ".html"}]
    assert files, "no dist assets found"
    offenders: list[str] = []
    for path in files:
        text = path.read_text(encoding="utf-8", errors="replace")
        for url in set(re.findall(r"https?://[A-Za-z0-9./?#=_\-]+", text)):
            if not url.startswith(FRAMEWORK_URL_PREFIXES):
                offenders.append(f"{path.relative_to(DIST)}: {url}")
        # Protocol-relative external references (//cdn.example/x) are never allowed.
        for rel in set(re.findall(r"(?<![A-Za-z0-9:/\\])//[A-Za-z0-9.-]+\.[A-Za-z]{2,}", text)):
            offenders.append(f"{path.relative_to(DIST)}: {rel}")
    assert offenders == [], f"unexpected external URLs in dist: {sorted(offenders)}"


def test_css_has_no_external_import_or_url() -> None:
    for path in DIST.rglob("*.css"):
        text = path.read_text(encoding="utf-8", errors="replace")
        assert not re.search(r"@import|url\(\s*['\"]?https?://", text, re.IGNORECASE), path


def test_legacy_qb_test_hook_is_absent_from_production_dist() -> None:
    """The legacy ``__qb`` window hook is dev-only and must not ship in the production bundle."""
    offenders = [
        str(path.relative_to(DIST))
        for path in DIST.rglob("*")
        if path.is_file() and "__qb" in path.read_text(encoding="utf-8", errors="replace")
    ]
    assert offenders == [], f"__qb leaked into production dist: {offenders}"
