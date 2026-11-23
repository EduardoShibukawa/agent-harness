"""The ETL is a function of data/: two runs write byte-identical silver, quarantine and gold.

Only bronze (it stamps `_ingested_at`), gold/meta.json (`built_at_utc`) and refresh_status.json (beside gold,
ARCH-46) carry the run time.
Without this, a refactor of a step (ARCH-04) could not be checked by comparing bytes.
"""

from __future__ import annotations

import hashlib
from pathlib import Path

from tests.conftest import make_settings
from etl.pipeline import run_medallion_pipeline

RUN_STAMPED = {"gold/meta.json", "refresh_status.json"}  # both record when the run happened (ARCH-46)


def _hashes(medallion: Path) -> dict[str, str]:
    return {
        str(p.relative_to(medallion)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(medallion.rglob("*"))
        if p.is_file() and p.parts[len(medallion.parts)] != "bronze"
    }


def test_two_runs_write_identical_bytes(tmp_path: Path) -> None:
    first, second = tmp_path / "a", tmp_path / "b"
    run_medallion_pipeline(make_settings(first))
    run_medallion_pipeline(make_settings(second))
    a, b = _hashes(first / "medallion"), _hashes(second / "medallion")
    assert a.keys() == b.keys()
    assert {"gold/settlement_reconciliation.parquet", "gold/invoice_balances.parquet"} <= a.keys()
    differing = {name for name in a if a[name] != b[name]}
    assert differing <= RUN_STAMPED, differing
