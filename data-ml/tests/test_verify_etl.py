"""Behavioral tests for the generic DuckDB ETL verifier (real Parquet fixtures, no mocks)."""

from __future__ import annotations

import hashlib
import json
from pathlib import Path

import duckdb
import pytest

from hkit_data.verify_common import validate_payload, write_report
from hkit_data.verify_etl import main, verify_etl

COLUMNS = "id INTEGER, name VARCHAR, amount DOUBLE"
ROWS = [(1, "alpha", 1.0), (2, "beta", 2.0), (3, "gamma", 3.0)]


def write_parquet(path: Path, columns: str, rows: list[tuple]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    con = duckdb.connect()
    try:
        con.execute(f"CREATE TABLE t ({columns})")
        placeholders = ", ".join(["?"] * len(rows[0]))
        con.executemany(f"INSERT INTO t VALUES ({placeholders})", rows)
        con.execute("COPY t TO ? (FORMAT PARQUET)", [str(path)])
    finally:
        con.close()
    return path


def write_manifest(path: Path, bronze: int, silver: int, quarantine: int) -> Path:
    path.write_text(
        json.dumps(
            {
                "bronze_ingested": bronze,
                "silver_rows": silver,
                "quarantine_rows": quarantine,
            }
        ),
        encoding="utf-8",
    )
    return path


def pair(
    tmp_path: Path, columns: str = COLUMNS, rows: list[tuple] | None = None
) -> tuple[Path, Path]:
    base = tmp_path / "baseline"
    cand = tmp_path / "candidate"
    write_parquet(base / "data.parquet", COLUMNS, ROWS)
    write_parquet(cand / "data.parquet", columns, ROWS if rows is None else rows)
    return base, cand


def run(tmp_path: Path, **kwargs) -> dict:
    report = verify_etl(kwargs.pop("baseline"), kwargs.pop("candidate"), repo=tmp_path, **kwargs)
    validate_payload("verify_report.schema.json", report)
    return report


def rules(report: dict) -> set[str]:
    return {f["rule_id"] for f in report["findings"]}


# SPEC-H66:AC-2 — data recipe: schema, drift, primary key, conservation, redaction.
def test_identical_datasets_pass_and_persist(tmp_path: Path) -> None:
    base, cand = pair(tmp_path)
    manifest = write_manifest(tmp_path / "manifest.json", bronze=3, silver=3, quarantine=0)
    report = run(
        tmp_path,
        baseline=base,
        candidate=cand,
        manifest=manifest,
        check_idempotency=True,
    )

    assert report["verdict"] == "PASS"
    assert report["findings"] == []
    assert report["metrics"]["idempotent"] is True
    assert report["metrics"]["manifest_check.conservation_ok"] is True
    assert write_report(report, None, tmp_path).exists()


# SPEC-H66:AC-7 — data recipe: schema compatibility, drift, redaction canary.
def test_removed_column_fails_schema(tmp_path: Path) -> None:
    base, cand = pair(
        tmp_path, "id INTEGER, name VARCHAR", [(1, "alpha"), (2, "beta"), (3, "gamma")]
    )
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-SCHEMA-REMOVED" in rules(report)


def test_type_change_fails_schema(tmp_path: Path) -> None:
    rows = [(1, "alpha", "1.0"), (2, "beta", "2.0"), (3, "gamma", "3.0")]
    base, cand = pair(tmp_path, "id INTEGER, name VARCHAR, amount VARCHAR", rows)
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-SCHEMA-TYPE" in rules(report)


def test_mutated_row_reports_drift_and_hashed_sample(tmp_path: Path) -> None:
    rows = [(1, "alpha", 1.0), (2, "beta", 9.9), (3, "gamma", 3.0)]
    base, cand = pair(tmp_path, rows=rows)
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "FAIL"
    assert {"HG-ETL-ROW-DRIFT", "HG-ETL-ANTIJOIN"} <= rules(report)
    assert report["metrics"]["tables.data.parquet.changed_rows"] >= 1
    samples = json.loads(report["metrics"]["tables.data.parquet.changed_sample_hashes"])
    assert 1 <= len(samples) <= 5
    assert all(isinstance(value, str) for value in samples)


def test_added_only_row_is_detected_by_anti_join(tmp_path: Path) -> None:
    rows = [*ROWS, (4, "delta", 4.0)]
    base, cand = pair(tmp_path, rows=rows)
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-ANTIJOIN" in rules(report)
    assert report["metrics"]["tables.data.parquet.changed_rows"] >= 1


def test_duplicate_primary_key_fails(tmp_path: Path) -> None:
    rows = [(1, "alpha", 1.0), (1, "alpha", 1.0), (3, "gamma", 3.0)]
    base, cand = pair(tmp_path, rows=rows)
    report = run(tmp_path, baseline=base, candidate=cand, pk="id")

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-PK-DUPLICATE" in rules(report)


def test_broken_conservation_fails(tmp_path: Path) -> None:
    base, cand = pair(tmp_path)
    manifest = write_manifest(tmp_path / "manifest.json", bronze=10, silver=9, quarantine=0)
    report = run(tmp_path, baseline=base, candidate=cand, manifest=manifest)

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-CONSERVATION" in rules(report)


def test_unredacted_secret_fails(tmp_path: Path) -> None:
    rows = [(1, "sk-live-secret9876543210", 1.0), (2, "beta", 2.0), (3, "gamma", 3.0)]
    base, cand = pair(tmp_path, rows=rows)
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "FAIL"
    assert "HG-ETL-SECRET-LEAK" in rules(report)
    assert report["metrics"]["tables.data.parquet.unredacted_secrets"] == 1


def test_sandbox_leaves_baseline_byte_identical(tmp_path: Path) -> None:
    base, cand = pair(tmp_path)
    target = base / "data.parquet"
    before = hashlib.sha256(target.read_bytes()).hexdigest()
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "PASS"
    assert hashlib.sha256(target.read_bytes()).hexdigest() == before
    assert report["artifacts"]


def test_single_file_inputs_compare(tmp_path: Path) -> None:
    base = write_parquet(tmp_path / "base.parquet", COLUMNS, ROWS)
    cand = write_parquet(tmp_path / "cand.parquet", COLUMNS, ROWS)
    report = run(tmp_path, baseline=base, candidate=cand)

    assert report["verdict"] == "PASS"
    assert report["metrics"]["table_count"] == 1


@pytest.mark.parametrize("column", ["id", "name", "amount"])
def test_null_rate_delta_is_reported_per_column(tmp_path: Path, column: str) -> None:
    rows = [list(row) for row in ROWS]
    rows[0][["id", "name", "amount"].index(column)] = None
    base, cand = pair(tmp_path, rows=[tuple(row) for row in rows])
    report = run(tmp_path, baseline=base, candidate=cand)

    assert "HG-ETL-NULL-DELTA" in rules(report)
    assert report["metrics"][f"tables.data.parquet.null_rate_delta.{column}"] > 0.10


def _conservation_cli(tmp_path: Path, quarantine_rows: list[tuple], capsys) -> tuple[int, dict]:
    silver = write_parquet(tmp_path / "silver.parquet", COLUMNS, ROWS)
    quarantine = write_parquet(tmp_path / "quarantine.parquet", COLUMNS, quarantine_rows)
    code = main(
        ["conservation", "--silver", str(silver), "--quarantine", str(quarantine), "--json"]
    )
    return code, json.loads(capsys.readouterr().out.strip())


def test_conservation_json_passes_on_clean_parquet(tmp_path: Path, capsys) -> None:
    code, payload = _conservation_cli(tmp_path, ROWS[:2], capsys)

    assert code == 0
    assert payload == {"silver_rows": 3, "quarantine_rows": 2, "leaks": 0}


def test_conservation_fails_nonzero_on_unredacted_secret(tmp_path: Path, capsys) -> None:
    code, payload = _conservation_cli(tmp_path, [(1, "sk-live-secret9876543210", 1.0)], capsys)

    assert code != 0
    assert payload["leaks"] == 1


def test_conservation_missing_input_fails_nonzero(tmp_path: Path, capsys) -> None:
    missing = tmp_path / "missing.parquet"
    code = main(["conservation", "--silver", str(missing), "--quarantine", str(missing), "--json"])
    assert code != 0
    assert capsys.readouterr().out.strip() == ""


def test_default_baseline_candidate_mode_unchanged(tmp_path: Path) -> None:
    base, cand = pair(tmp_path)
    assert main(["--baseline", str(base), "--candidate", str(cand), "--repo", str(tmp_path)]) == 0
