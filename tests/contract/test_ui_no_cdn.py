"""Phase 4 runtime isolation and size budget for the /ui payload.

Everything the browser loads is same-origin; the CSP forbids third-party scripts.
The byte budgets are documented in SPEC-005 §8 and guard against accidental growth.
"""

from __future__ import annotations

import re
from html.parser import HTMLParser
from pathlib import Path
from typing import Any

UI = Path(__file__).resolve().parent.parent.parent / "src" / "copilot" / "ui"
HTML_PATH = UI / "index.html"
CSS_PATH = UI / "css" / "tokens.css"
JS_FILES = sorted(UI.glob("js/**/*.js"))

# Documented in SPEC-005 §8. Headroom ~34% over the Phase-4 baseline (114,731 B total).
MAX_HTML_BYTES = 2 * 1024
MAX_CSS_BYTES = 16 * 1024
MAX_JS_FILE_BYTES = 24 * 1024
MAX_TOTAL_BYTES = 150 * 1024


class AssetAudit(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.references: list[tuple[str, str, str]] = []  # tag, attribute, value
        self.scripts: list[dict[str, str]] = []
        self.inline_handlers: list[tuple[str, str]] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        values = {key: (value or "") for key, value in attrs}
        if tag == "script":
            self.scripts.append(values)
        for key, value in values.items():
            if key in {"src", "href"}:
                self.references.append((tag, key, value))
            if key.startswith("on"):
                self.inline_handlers.append((tag, key))


def test_served_html_has_only_same_origin_assets(chat_app_factory: Any) -> None:
    # This asset audit is about the legacy shell: pin it, now that the default serves web/dist.
    client = chat_app_factory(ui_impl="legacy")
    response = client.get("/")
    assert response.status_code == 200

    doc = AssetAudit()
    doc.feed(response.text)
    external = [f"<{tag} {attr}={value}>" for tag, attr, value in doc.references if re.match(r"https?://|//", value)]
    assert external == [], f"third-party asset references: {external}"

    # No inline script, no inline event handler; the one module is loaded from /ui/.
    assert len(doc.scripts) == 1
    assert doc.scripts[0].get("type") == "module"
    assert doc.scripts[0].get("src") == "/ui/js/main.js"
    assert not doc.scripts[0].get("innerHTML"), "an inline script body is not allowed"
    assert doc.inline_handlers == [], f"inline handlers: {doc.inline_handlers}"

    # Every referenced local asset is actually served by this app.
    for _tag, attr, value in doc.references:
        if attr in {"src", "href"} and value.startswith("/ui/"):
            assert client.get(value).status_code == 200, value


def test_csp_forbids_third_party_scripts(chat_app_factory: Any) -> None:
    csp = chat_app_factory().get("/").headers["Content-Security-Policy"]
    assert "default-src 'self'" in csp
    assert "script-src 'self'" in csp
    assert "frame-ancestors 'none'" in csp
    assert "http://" not in csp and "https://" not in csp, csp
    script_directive = next(part for part in csp.split(";") if part.strip().startswith("script-src"))
    assert "'unsafe-inline'" not in script_directive and "'unsafe-eval'" not in script_directive


def test_css_has_no_external_urls() -> None:
    css = CSS_PATH.read_text(encoding="utf-8")
    assert not re.search(r"@import|url\(\s*['\"]?https?://", css, re.IGNORECASE)


def test_ui_payload_stays_within_the_documented_byte_budget() -> None:
    sizes = {str(path.relative_to(UI)): path.stat().st_size for path in [HTML_PATH, CSS_PATH, *JS_FILES]}
    total = sum(sizes.values())
    report = ", ".join(f"{name}={size}B" for name, size in sizes.items())

    assert sizes["index.html"] <= MAX_HTML_BYTES, report
    assert sizes["css/tokens.css"] <= MAX_CSS_BYTES, report
    oversized = {name: size for name, size in sizes.items() if name.endswith(".js") and size > MAX_JS_FILE_BYTES}
    assert oversized == {}, f"{report}; oversized JS: {oversized}"
    assert total <= MAX_TOTAL_BYTES, f"{total}B > {MAX_TOTAL_BYTES}B: {report}"


def test_the_ui_is_revalidated_so_an_update_never_runs_stale_modules(chat_app_factory) -> None:
    """Found in the round-8 sweep: without Cache-Control the browser kept an old router.js after an update."""
    client = chat_app_factory()
    for path in ("/ui/js/router.js", "/ui/js/main.js", "/ui/css/tokens.css", "/", "/c/cus_iufrdrca/chat"):
        response = client.get(path)
        assert response.status_code == 200 and response.headers.get("cache-control") == "no-cache", path
    etag = client.get("/ui/js/router.js").headers["etag"]
    assert client.get("/ui/js/router.js", headers={"If-None-Match": etag}).status_code == 304
    assert "cache-control" not in {k.lower() for k in client.get("/api/customers").headers}
