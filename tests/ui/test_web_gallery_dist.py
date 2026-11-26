"""The development component gallery route must not ship in production assets."""

from pathlib import Path

import pytest

DIST = Path(__file__).resolve().parents[2] / "web" / "dist"
pytestmark = pytest.mark.skipif(
    not DIST.is_dir(), reason="web/dist not built (product web app not vendored in this repo)"
)


def test_design_system_gallery_route_is_absent_from_production_dist() -> None:
    assets = [path for path in DIST.rglob("*") if path.is_file()]
    assert assets, "no production web assets found; build the web app first"

    leaked = [
        str(path.relative_to(DIST))
        for path in assets
        if "__gallery" in path.read_text(encoding="utf-8", errors="replace")
    ]
    assert leaked == [], f"development gallery route leaked into production assets: {leaked}"
