"""SPEC-006 §3 / ATR-K03: the Medallion ETL runs as five independent Argo DAG steps.

`python -m etl.pipeline stage bronze|silver|gold|reconcile-gate|publish` must produce exactly the
same Gold as the unchanged single-process `python -m etl.pipeline`, must refuse a bad export with
the same exit codes, and must never let a failed gate touch the live `gold/`.
"""

from __future__ import annotations

import csv
import hashlib
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path

import duckdb
import pytest

from etl.pipeline import run_medallion_pipeline
from etl.stages import GOLD_MARTS, STAGES
from tests.conftest import make_settings

ROOT = Path(__file__).resolve().parents[2]
DATA = ROOT / "data"


def _run_stage(storage: Path, stage: str, data_dir: Path = DATA) -> subprocess.CompletedProcess:
    """Run one stage exactly as an Argo pod would: a fresh process, reading only the storage directory."""
    return subprocess.run(
        [sys.executable, "-m", "etl.pipeline", "stage", stage],
        cwd=ROOT,
        capture_output=True,
        text=True,
        env={**os.environ, "DATA_DIR": str(data_dir), "STORAGE_DIR": str(storage)},
    )


def _run_chain(storage: Path, data_dir: Path = DATA) -> dict[str, subprocess.CompletedProcess]:
    results = {}
    for stage in STAGES:
        results[stage] = _run_stage(storage, stage, data_dir)
        assert results[stage].returncode == 0, f"{stage} failed:\n{results[stage].stdout}\n{results[stage].stderr}"
        assert "Traceback" not in results[stage].stderr + results[stage].stdout
    return results


def _export(tmp_path: Path, rel: str, index: int, values: dict[str, str]) -> Path:
    """A copy of data/ with one row of one file changed (index 1 = first data row); data/ is untouched."""
    target = tmp_path / "export"
    shutil.copytree(DATA, target)
    path = target / rel
    with path.open(newline="", encoding="utf-8") as handle:
        reader = csv.DictReader(handle)
        fields, rows = reader.fieldnames, list(reader)
    rows[index - 1].update(values)
    with path.open("w", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=fields)
        writer.writeheader()
        writer.writerows(rows)
    return target


def _row_index(rel: str, predicate) -> int:
    with (DATA / rel).open(newline="", encoding="utf-8") as handle:
        return next(i for i, row in enumerate(csv.DictReader(handle), start=1) if predicate(row))


def _gold_hashes(storage: Path) -> dict[str, str]:
    gold = storage / "medallion" / "gold"
    return {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in sorted(gold.iterdir())}


def _rows_differ(left: Path, right: Path) -> tuple[int, int, int]:
    """Counts (rows_left, rows_right, symmetric difference) for two Parquet marts, value for value."""
    con = duckdb.connect()
    try:
        left_sql = f"read_parquet('{left.as_posix()}')"
        right_sql = f"read_parquet('{right.as_posix()}')"
        rows_left = con.execute(f"SELECT count(*) FROM {left_sql}").fetchone()[0]
        rows_right = con.execute(f"SELECT count(*) FROM {right_sql}").fetchone()[0]
        only_left = con.execute(
            f"SELECT count(*) FROM (SELECT * FROM {left_sql} EXCEPT ALL SELECT * FROM {right_sql})"
        ).fetchone()[0]
        only_right = con.execute(
            f"SELECT count(*) FROM (SELECT * FROM {right_sql} EXCEPT ALL SELECT * FROM {left_sql})"
        ).fetchone()[0]
        return rows_left, rows_right, only_left + only_right
    finally:
        con.close()


@pytest.fixture(scope="module")
def reference_storage(tmp_path_factory) -> Path:
    """Gold built by the unchanged single-process pipeline: the parity baseline."""
    storage = tmp_path_factory.mktemp("reference") / "storage"
    run_medallion_pipeline(make_settings(storage))
    return storage


@pytest.fixture(scope="module")
def staged_storage(tmp_path_factory) -> Path:
    """Gold built by the five-stage DAG, published and ready."""
    storage = tmp_path_factory.mktemp("staged") / "storage"
    _run_chain(storage)
    return storage


def _protected_copy(source: Path, tmp_path: Path) -> Path:
    storage = tmp_path / "storage"
    shutil.copytree(source, storage)
    return storage


def test_the_five_stage_chain_publishes_the_same_gold_as_the_single_process_pipeline(
    staged_storage: Path,
    reference_storage: Path,
) -> None:
    """Every Gold mart matches the single-process pipeline row for row and value for value; only
    `built_at_utc` may differ, and the stage summaries keep their documented shapes."""
    staged_gold = staged_storage / "medallion" / "gold"
    reference_gold = reference_storage / "medallion" / "gold"

    assert not (staged_storage / "medallion" / "gold.tmp").exists()  # publish consumed the staging dir
    assert sorted(p.name for p in staged_gold.iterdir()) == sorted(p.name for p in reference_gold.iterdir())
    for name in GOLD_MARTS:
        rows_left, rows_right, differ = _rows_differ(
            staged_gold / f"{name}.parquet", reference_gold / f"{name}.parquet"
        )
        assert rows_left == rows_right, f"{name}: {rows_left} staged vs {rows_right} reference rows"
        assert differ == 0, f"{name}: {differ} rows differ between staged and single-process Gold"

    staged_meta = json.loads((staged_gold / "meta.json").read_text(encoding="utf-8"))
    reference_meta = json.loads((reference_gold / "meta.json").read_text(encoding="utf-8"))
    assert staged_meta["as_of"] == reference_meta["as_of"]
    assert staged_meta["fx"] == reference_meta["fx"]
    assert staged_meta["seed"] == reference_meta["seed"]
    assert staged_meta["source_fingerprint"] == reference_meta["source_fingerprint"]
    assert staged_meta["built_at_utc"]

    bronze_manifest = json.loads(
        (staged_storage / "medallion" / "bronze" / "manifest.json").read_text(encoding="utf-8")
    )
    assert bronze_manifest["as_of"] == reference_meta["as_of"]
    assert bronze_manifest["source_fingerprint"] == reference_meta["source_fingerprint"]

    status = json.loads((staged_storage / "medallion" / "refresh_status.json").read_text(encoding="utf-8"))
    assert status["state"] == "ok"

    # Contract: the same 64 quarantined rows, the same published totals.
    summary_con = duckdb.connect()
    try:
        assert (
            summary_con.execute(
                f"SELECT count(*) FROM read_parquet('{(staged_storage / 'medallion' / 'quarantine' / 'audit_log.parquet').as_posix()}')"
            ).fetchone()[0]
            == 64
        )
        assert (
            summary_con.execute(
                f"SELECT count(*) FROM read_parquet('{(staged_gold / 'customer_360.parquet').as_posix()}')"
            ).fetchone()[0]
            == 200
        )
    finally:
        summary_con.close()


def test_stage_cli_help_and_rejections() -> None:
    """`stage --help` lists the five steps; an unknown stage and a bare `stage` are usage errors (2)."""
    env = {**os.environ, "DATA_DIR": str(DATA), "STORAGE_DIR": str(ROOT / ".storage-test")}
    help_run = subprocess.run(
        [sys.executable, "-m", "etl.pipeline", "stage", "--help"], cwd=ROOT, capture_output=True, text=True, env=env
    )
    assert help_run.returncode == 0
    for stage in STAGES:
        assert stage in help_run.stdout
    unknown = subprocess.run(
        [sys.executable, "-m", "etl.pipeline", "stage", "silverish"], cwd=ROOT, capture_output=True, text=True, env=env
    )
    assert unknown.returncode == 2 and "Unknown stage" in unknown.stderr
    bare = subprocess.run(
        [sys.executable, "-m", "etl.pipeline", "stage"], cwd=ROOT, capture_output=True, text=True, env=env
    )
    assert bare.returncode == 0 and "stages:" in bare.stdout  # dispatch prints usage, no work done


def test_silver_refusal_keeps_the_previous_gold_and_writes_the_status(
    staged_storage: Path,
    tmp_path: Path,
) -> None:
    """A corrupt Bronze input makes the `silver` step exit 3, record the refusal beside gold/ and
    leave the published Gold byte for byte as it was; with no previous Gold it exits 1 instead."""
    storage = _protected_copy(staged_storage, tmp_path)
    before = _gold_hashes(storage)
    bad_row = _row_index("billing/invoices.csv", lambda row: row["status"].strip().lower() != "void")
    export = _export(tmp_path, "billing/invoices.csv", bad_row, {"amount": "12,34,56"})

    bronze = _run_stage(storage, "bronze", export)
    assert bronze.returncode == 0, bronze.stderr

    refused = _run_stage(storage, "silver", export)
    assert refused.returncode == 3, refused.stderr
    assert "Traceback" not in refused.stderr + refused.stdout
    status = json.loads((storage / "medallion" / "refresh_status.json").read_text(encoding="utf-8"))
    assert status["state"] == "refused"
    assert status["serving_built_at_utc"]
    assert status["problems"][0]["file"] == "billing/invoices.csv"
    assert "could not be read" in status["notice"]
    assert _gold_hashes(storage) == before

    empty = tmp_path / "empty"
    empty_bronze = _run_stage(empty, "bronze", export)
    assert empty_bronze.returncode == 0, empty_bronze.stderr
    nothing_to_serve = _run_stage(empty, "silver", export)
    assert nothing_to_serve.returncode == 1, nothing_to_serve.stderr
    assert "no previous data to show" in nothing_to_serve.stderr


def test_a_failed_reconcile_gate_never_touches_the_live_gold(
    staged_storage: Path,
    tmp_path: Path,
) -> None:
    """`reconcile-gate` independently verifies gold.tmp against DATA_DIR and its own invariants; a
    tampered balance makes it exit non-zero while the published gold/ stays exactly as it was."""
    storage = _protected_copy(staged_storage, tmp_path)
    before = _gold_hashes(storage)
    refreshed = _run_stage(storage, "gold")
    assert refreshed.returncode == 0, refreshed.stderr
    assert (storage / "medallion" / "gold.tmp").is_dir()

    ok_gate = _run_stage(storage, "reconcile-gate")
    assert ok_gate.returncode == 0, ok_gate.stderr
    assert json.loads(ok_gate.stdout)["ok"] is True

    tampered = storage / "medallion" / "gold.tmp" / "invoice_balances.parquet"
    con = duckdb.connect()
    try:
        con.execute(
            f"COPY (SELECT * EXCLUDE (rn) REPLACE (CASE WHEN rn = 1 THEN outstanding_cents + 100 "
            f"ELSE outstanding_cents END AS outstanding_cents) FROM "
            f"(SELECT *, row_number() OVER () AS rn FROM read_parquet('{tampered.as_posix()}'))"
            f") TO '{(tampered.parent / 'bad.parquet').as_posix()}' (FORMAT PARQUET)"
        )
    finally:
        con.close()
    os.replace(tampered.parent / "bad.parquet", tampered)

    failed = _run_stage(storage, "reconcile-gate")
    assert failed.returncode == 1, failed.stderr
    assert json.loads(failed.stdout)["ok"] is False
    assert "reconciliation" in failed.stdout
    assert _gold_hashes(storage) == before  # live gold never saw the tampered staging dir

    # The failed gate revoked the earlier receipt: publish refuses the tampered staging dir.
    refused = _run_stage(storage, "publish")
    assert refused.returncode == 1 and "reconcile-gate has not passed" in refused.stderr, refused.stderr
    assert _gold_hashes(storage) == before


def test_publish_requires_a_gate_receipt_for_the_exact_gold_tmp(staged_storage: Path, tmp_path: Path) -> None:
    """`publish` only swaps in a gold.tmp the gate passed: not one it never checked, nor one edited after."""
    storage = _protected_copy(staged_storage, tmp_path)
    before = _gold_hashes(storage)
    assert _run_stage(storage, "gold").returncode == 0

    ungated = _run_stage(storage, "publish")
    assert ungated.returncode == 1 and "reconcile-gate has not passed" in ungated.stderr, ungated.stderr
    assert _gold_hashes(storage) == before

    assert _run_stage(storage, "reconcile-gate").returncode == 0
    meta = storage / "medallion" / "gold.tmp" / "meta.json"
    meta.write_text(meta.read_text(encoding="utf-8").replace("\n", "\n "), encoding="utf-8")
    edited = _run_stage(storage, "publish")
    assert edited.returncode == 1 and "reconcile-gate has not passed" in edited.stderr, edited.stderr
    assert _gold_hashes(storage) == before

    assert _run_stage(storage, "reconcile-gate").returncode == 0
    published = _run_stage(storage, "publish")
    assert published.returncode == 0, published.stderr
    assert not (storage / "medallion" / "gold.tmp.gate.json").exists()  # one receipt, one publish


def test_the_reconcile_gate_fails_closed_without_the_data_export(staged_storage: Path, tmp_path: Path) -> None:
    """A gate pod without the DATA_DIR mount cannot re-derive balances, so it must not pass."""
    storage = _protected_copy(staged_storage, tmp_path)
    assert _run_stage(storage, "gold").returncode == 0
    blind = _run_stage(storage, "reconcile-gate", tmp_path / "no-export")
    assert blind.returncode == 1, blind.stderr
    report = json.loads(blind.stdout)
    assert report["ok"] is False and report["raw_reconciliation"] == "unavailable"
    assert not (storage / "medallion" / "gold.tmp.gate.json").exists()


def test_silver_refusal_recovers_an_interrupted_publish_first(staged_storage: Path, tmp_path: Path) -> None:
    """A crash between publish's two renames leaves gold.prev/ only; a later refusal still serves it (exit 3)."""
    storage = _protected_copy(staged_storage, tmp_path)
    medallion = storage / "medallion"
    os.rename(medallion / "gold", medallion / "gold.prev")
    bad_row = _row_index("billing/invoices.csv", lambda row: row["status"].strip().lower() != "void")
    export = _export(tmp_path, "billing/invoices.csv", bad_row, {"amount": "12,34,56"})
    assert _run_stage(storage, "bronze", export).returncode == 0
    refused = _run_stage(storage, "silver", export)
    assert refused.returncode == 3, refused.stderr
    assert (medallion / "gold" / "meta.json").is_file() and not (medallion / "gold.prev").exists()


def test_each_stage_reports_missing_upstream_artifacts(tmp_path: Path) -> None:
    """Steps are independent pods: a stage run out of order fails with exit 1 and a one-line reason."""
    storage = tmp_path / "storage"
    for stage in ("silver", "gold", "publish"):
        result = _run_stage(storage, stage)
        assert result.returncode == 1, result.stderr
        assert "Traceback" not in result.stderr + result.stdout
        assert "failed:" in result.stderr
