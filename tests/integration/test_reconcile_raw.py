"""D10: an independent second opinion on the gold figures, straight from data/*.csv.

scripts/reconcile_raw.py recomputes the DAT-001 headline totals and the Brindlecove figures
with plain DuckDB SQL over the raw exports, sharing no code with etl/. These tests make it
part of `make test`: the two implementations must agree, it must read data/ only, and it must
actually be able to see a wrong gold value.
"""

from __future__ import annotations

import ast
import hashlib
import shutil
import sys
from pathlib import Path

import duckdb

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "reconcile_raw.py"
sys.path.insert(0, str(SCRIPT.parent))

import reconcile_raw  # noqa: E402
from tests.conftest import copy_shared_gold  # noqa: E402


def _hashes(directory: Path) -> dict[str, str]:
    return {
        str(p.relative_to(directory)): hashlib.sha256(p.read_bytes()).hexdigest()
        for p in sorted(directory.rglob("*"))
        if p.is_file()
    }


def test_the_raw_csvs_and_gold_agree_on_every_headline_figure(shared_gold_storage: Path) -> None:
    data = ROOT / "data"
    before = _hashes(data)
    figures = {f.name: f for f in reconcile_raw.reconcile(data, shared_gold_storage / "medallion" / "gold")}
    assert _hashes(data) == before, "the reconciliation must only read data/"

    # The DAT-001 totals and the Brindlecove figures, computed from the raw files.
    expected_raw = {
        "active customers": 200,
        "overdue USD cents": 101314311,
        "overdue CAD cents": 66090182,
        "customers with an overdue balance": 110,
        "invoices more than 90 days late": 13,
        "Brindlecove outstanding cents": 377906,
        "Brindlecove overdue cents": 317221,
        "Brindlecove oldest overdue invoice": "QL-01702 (9 days)",
        "Brindlecove paid in the last 30 days, cents": 230411,
        "Brindlecove net settled in the bank from those payments, cents": 149873,
        "invoices whose customer, currency, balance or lateness differ": 0,
    }
    for name, value in expected_raw.items():
        assert figures[name].raw == value, (name, figures[name])
    disagreeing = [f for f in figures.values() if not f.ok]
    assert disagreeing == []


def test_a_wrong_gold_value_is_caught(shared_gold_storage: Path, tmp_path: Path) -> None:
    gold = copy_shared_gold(tmp_path / "medallion") / "gold"
    target = gold / "invoice_balances.parquet"
    con = duckdb.connect()
    con.execute(
        f"COPY (SELECT * REPLACE (CASE WHEN number = 'QL-01702' THEN outstanding_cents + 1 "
        f"ELSE outstanding_cents END AS outstanding_cents) FROM read_parquet('{target}')) "
        f"TO '{tmp_path / 'tampered.parquet'}' (FORMAT parquet)"
    )
    con.close()
    shutil.move(tmp_path / "tampered.parquet", target)

    bad = {f.name for f in reconcile_raw.reconcile(ROOT / "data", gold) if not f.ok}
    assert bad == {"overdue USD cents", "invoices whose customer, currency, balance or lateness differ"}
    assert reconcile_raw.main(["--gold", str(gold)]) == 1


def test_the_reconciliation_shares_no_code_with_the_pipeline() -> None:
    tree = ast.parse(SCRIPT.read_text(encoding="utf-8"))
    imported: set[str] = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Import):
            imported.update(alias.name.split(".")[0] for alias in node.names)
        elif isinstance(node, ast.ImportFrom) and node.module:
            imported.add(node.module.split(".")[0])
    assert imported <= {"__future__", "argparse", "sys", "dataclasses", "pathlib", "duckdb"}, imported
    source = SCRIPT.read_text(encoding="utf-8")
    assert "'silver'" not in source and "silver/" not in source and '"silver"' not in source
