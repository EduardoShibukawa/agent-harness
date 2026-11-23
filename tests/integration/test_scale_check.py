"""Scale evidence (architecture `scale`): the synthesized export is exact, and the pipeline scales linearly.

`scripts/scale_check.py` writes an N-times export to a temp dir (never `data/`): factor 1 must be the
export byte for byte, and factor 2 must double every gold count, so the 10x/30x numbers in SPEC-001 and
the README measure the same data shape, not a different one."""

from __future__ import annotations

import filecmp
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
sys.path.insert(0, str(ROOT / "scripts"))

from scale_check import DATA, run, synthesize  # noqa: E402


def test_factor_one_is_the_export_byte_for_byte(tmp_path: Path) -> None:
    synthesize(tmp_path / "x1", 1)
    for src in DATA.rglob("*"):
        if src.is_file():
            assert filecmp.cmp(src, tmp_path / "x1" / src.relative_to(DATA), shallow=False), src


def test_factor_two_doubles_every_gold_count_and_never_touches_data(tmp_path: Path) -> None:
    before = {p: p.stat().st_mtime_ns for p in DATA.rglob("*") if p.is_file()}
    one, two = run(1, tmp_path), run(2, tmp_path)
    assert one["gold"] == {"active_customers": 200, "overdue_customers": 110}
    assert two["gold"] == {"active_customers": 400, "overdue_customers": 220}
    assert two["quarantine_rows"] == 2 * one["quarantine_rows"] and two["input_rows"] == 2 * one["input_rows"]
    assert {p: p.stat().st_mtime_ns for p in DATA.rglob("*") if p.is_file()} == before
