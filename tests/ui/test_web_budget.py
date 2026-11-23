"""Gzip byte budgets + build provenance for the production web bundle (SPEC-005 §8, plan §6.5).

The assertions run against ``web/dist/`` exactly as emitted by ``make web-build``. A module fixture
rebuilds it once (captured, so the oracle stdout stays clean before pytest's own output) and the
provenance test proves the audited bytes belong to the checked-out commit: ``build.json`` and the
``<meta name="qb-build">`` tag both carry the short HEAD sha.
"""

from __future__ import annotations

import gzip
import json
import re
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
WEB = ROOT / "web"
DIST = WEB / "dist"

# Documented in SPEC-005 §8 / plan §6.5. Headroom is intentional; the gate is gzip size, not raw.
MAX_JS_GZIP_BYTES = 250 * 1024
MAX_CSS_GZIP_BYTES = 40 * 1024
MAX_HTML_BYTES = 4 * 1024


@pytest.fixture(scope="module", autouse=True)
def _build_web_dist() -> None:
    """Build the bundle once for this module; fail loudly if Vite cannot produce it."""
    result = subprocess.run(["make", "web-build"], cwd=ROOT, capture_output=True, text=True, check=False)
    assert result.returncode == 0, f"make web-build failed:\n{result.stdout}\n{result.stderr}"
    assert (DIST / "index.html").is_file(), "web-build did not emit dist/index.html"


def _gzip_size(path: Path) -> int:
    return len(gzip.compress(path.read_bytes(), compresslevel=9, mtime=0))


def test_web_dist_is_built() -> None:
    assert (DIST / "index.html").is_file()
    assert list(DIST.glob("assets/*.js")), "no JS asset found in web/dist/assets"


def test_total_js_stays_within_the_gzip_budget() -> None:
    js = sorted(set(DIST.glob("assets/**/*.js")))
    assert js, "no JS asset found"
    sizes = {p.name: _gzip_size(p) for p in js}
    total = sum(sizes.values())
    report = ", ".join(f"{name}={size}B gzip" for name, size in sizes.items())
    assert total <= MAX_JS_GZIP_BYTES, f"{total}B gzip > {MAX_JS_GZIP_BYTES}B: {report}"
    for name, size in sizes.items():
        assert size <= MAX_JS_GZIP_BYTES, f"{name}: {size}B gzip > {MAX_JS_GZIP_BYTES}B"


def test_total_css_stays_within_the_gzip_budget() -> None:
    css = sorted(set(DIST.glob("assets/**/*.css")))
    assert css, "no CSS asset found"
    sizes = {p.name: _gzip_size(p) for p in css}
    total = sum(sizes.values())
    report = ", ".join(f"{name}={size}B gzip" for name, size in sizes.items())
    assert total <= MAX_CSS_GZIP_BYTES, f"{total}B gzip > {MAX_CSS_GZIP_BYTES}B: {report}"


def test_index_html_stays_within_budget() -> None:
    size = (DIST / "index.html").stat().st_size
    assert size <= MAX_HTML_BYTES, f"index.html {size}B > {MAX_HTML_BYTES}B"


@pytest.mark.requires_git
def test_build_provenance_matches_the_checked_out_commit() -> None:
    info = json.loads((DIST / "build.json").read_text(encoding="utf-8"))
    expected = subprocess.run(
        ["git", "rev-parse", "--short=12", "HEAD"], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout.strip()
    assert info.get("ui_impl") == "web", info
    assert info.get("sha") == expected, f"build.json sha {info.get('sha')!r} != HEAD {expected!r}"
    html = (DIST / "index.html").read_text(encoding="utf-8")
    meta = re.search(r'<meta\s+name="qb-build"\s+content="([^"]+)"', html)
    assert meta is not None, "index.html is missing <meta name=qb-build>"
    assert meta.group(1) == expected, f"qb-build meta {meta.group(1)!r} != HEAD {expected!r}"
