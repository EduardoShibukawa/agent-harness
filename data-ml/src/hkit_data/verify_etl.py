"""Generic ETL verifier: schema/checksum/PK/NULL diff, conservation, sandbox, idempotency."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import shutil
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

import duckdb

from hkit_data.verify_common import (
    _contains_unredacted_secret,
    build_report,
    exit_code,
    finding,
    flatten_metrics,
    print_verdict,
    write_report,
)

IDENT = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
NULL_DELTA_WARN = 0.10
SECRET_SAMPLE = 200


def discover_tables(root: Path) -> dict[str, Path]:
    if root.is_file():
        return {root.name: root}
    return {
        p.relative_to(root).as_posix(): p for p in sorted(root.rglob("*.parquet")) if p.is_file()
    }


def quote_ident(name: str) -> str:
    if not IDENT.match(name):
        raise ValueError(f"unsafe identifier: {name!r}")
    return f'"{name}"'


def sandbox_copy(src: Path, dest: Path) -> str:
    """Clone the dataset (APFS copy-on-write first) so the baseline is never mutated."""
    dest.parent.mkdir(parents=True, exist_ok=True)
    if sys.platform == "darwin":
        args = ["cp", "-c"] + (["-R"] if src.is_dir() else [])
        done = subprocess.run([*args, str(src), str(dest)], capture_output=True, check=False)
        if done.returncode == 0:
            return "apfs-clone"
    if src.is_dir():
        shutil.copytree(src, dest)
    else:
        shutil.copy2(src, dest)
    return "copy"


def tree_digest(root: Path) -> str:
    h = hashlib.sha256()
    paths = [root] if root.is_file() else sorted(p for p in root.rglob("*") if p.is_file())
    for path in paths:
        h.update(path.name.encode())
        h.update(path.read_bytes())
    return h.hexdigest()


def describe(con: duckdb.DuckDBPyConnection, path: Path) -> dict[str, str]:
    rows = con.execute("DESCRIBE SELECT * FROM read_parquet(?)", [str(path)]).fetchall()
    return {str(row[0]): str(row[1]) for row in rows}


def checksum(con: duckdb.DuckDBPyConnection, path: Path) -> tuple[int, int]:
    row = con.execute(
        "SELECT COUNT(*), SUM(CAST(hash(t) AS DECIMAL(38,0))) FROM read_parquet(?) t",
        [str(path)],
    ).fetchone()
    count = int(row[0] or 0)
    total = int(row[1]) if row[1] is not None else 0
    return count, total


def null_rate(con: duckdb.DuckDBPyConnection, path: Path, column: str) -> float:
    col = quote_ident(column)
    sql = f"SELECT COUNT(*), COUNT(*) FILTER (WHERE {col} IS NULL) FROM read_parquet(?)"
    total, missing = con.execute(sql, [str(path)]).fetchone()
    return (int(missing) / int(total)) if total else 0.0


def duplicate_keys(con: duckdb.DuckDBPyConnection, path: Path, pk: str) -> int:
    col = quote_ident(pk)
    sql = f"SELECT COUNT(*) FROM (SELECT {col} FROM read_parquet(?) GROUP BY 1 HAVING COUNT(*) > 1)"
    return int(con.execute(sql, [str(path)]).fetchone()[0] or 0)


def changed_rows(
    con: duckdb.DuckDBPyConnection, baseline: Path, candidate: Path
) -> tuple[int, list[str]]:
    diff = (
        "(SELECT * FROM read_parquet(?) EXCEPT ALL SELECT * FROM read_parquet(?)) "
        "UNION ALL "
        "(SELECT * FROM read_parquet(?) EXCEPT ALL SELECT * FROM read_parquet(?))"
    )
    params = [str(baseline), str(candidate), str(candidate), str(baseline)]
    count = int(con.execute(f"SELECT COUNT(*) FROM ({diff})", params).fetchone()[0] or 0)
    sample_sql = f"SELECT CAST(hash(t) AS VARCHAR) FROM ({diff}) t LIMIT 5"
    sample = [str(r[0]) for r in con.execute(sample_sql, params).fetchall()]
    return count, sample


def secret_hits(con: duckdb.DuckDBPyConnection, path: Path, columns: list[str]) -> int:
    hits = 0
    for column in columns:
        col = quote_ident(column)
        sql = f"SELECT DISTINCT CAST({col} AS VARCHAR) FROM read_parquet(?) LIMIT {SECRET_SAMPLE}"
        for (value,) in con.execute(sql, [str(path)]).fetchall():
            if value is not None and _contains_unredacted_secret(str(value)):
                hits += 1
    return hits


def compare_table(
    con: duckdb.DuckDBPyConnection, rel: str, base: Path, cand: Path, findings: list[dict[str, str]]
) -> dict[str, Any]:
    base_schema = describe(con, base)
    cand_schema = describe(con, cand)
    metrics: dict[str, Any] = {"columns": len(base_schema)}
    removed = sorted(set(base_schema) - set(cand_schema))
    added = sorted(set(cand_schema) - set(base_schema))
    if removed:
        findings.append(
            finding("HG-ETL-SCHEMA-REMOVED", "error", f"columns removed: {removed}", rel)
        )
    if removed and len(removed) == len(added) == 1:
        findings.append(
            finding("HG-ETL-SCHEMA-RENAMED", "error", f"column renamed {removed[0]!r}", rel)
        )
    for column in sorted(set(base_schema) & set(cand_schema)):
        if base_schema[column] != cand_schema[column]:
            findings.append(
                finding(
                    "HG-ETL-SCHEMA-TYPE",
                    "error",
                    f"column {column!r} type {base_schema[column]} -> {cand_schema[column]}",
                    rel,
                )
            )
    base_count, base_hash = checksum(con, base)
    cand_count, cand_hash = checksum(con, cand)
    metrics.update(
        baseline_rows=base_count,
        candidate_rows=cand_count,
        baseline_sum_hash=str(base_hash),
        candidate_sum_hash=str(cand_hash),
    )
    if (base_count, base_hash) != (cand_count, cand_hash):
        findings.append(
            finding(
                "HG-ETL-ROW-DRIFT",
                "error",
                f"checksum drift baseline=({base_count},{base_hash}) "
                f"candidate=({cand_count},{cand_hash})",
                rel,
            )
        )
    common = sorted(set(base_schema) & set(cand_schema))
    if not removed and common:
        changed, sample = changed_rows(con, base, cand)
        metrics["changed_rows"] = changed
        metrics["changed_sample_hashes"] = sample
        if changed:
            findings.append(
                finding("HG-ETL-ANTIJOIN", "error", f"{changed} rows differ (EXCEPT ALL)", rel)
            )
    null_deltas: dict[str, float] = {}
    for column in common:
        delta = null_rate(con, cand, column) - null_rate(con, base, column)
        null_deltas[column] = round(delta, 6)
        if delta > NULL_DELTA_WARN:
            findings.append(
                finding(
                    "HG-ETL-NULL-DELTA",
                    "warn",
                    f"NULL rate for {column!r} increased by {delta:.2%}",
                    rel,
                )
            )
    metrics["null_rate_delta"] = null_deltas
    string_columns = [c for c, t in cand_schema.items() if "VARCHAR" in t.upper()]
    leaks = secret_hits(con, cand, string_columns)
    metrics["unredacted_secrets"] = leaks
    if leaks:
        findings.append(
            finding("HG-ETL-SECRET-LEAK", "error", f"{leaks} unredacted secret values", rel)
        )
    return metrics


def check_manifest(
    path: Path, max_quarantine_bps: int, findings: list[dict[str, str]]
) -> dict[str, Any]:
    data = json.loads(path.read_text(encoding="utf-8"))
    bronze = data.get("bronze_ingested")
    silver = data.get("silver_rows")
    quarantine = data.get("quarantine_rows")
    if not all(isinstance(v, int) for v in (bronze, silver, quarantine)):
        findings.append(
            finding(
                "HG-ETL-MANIFEST-SHAPE", "error", "manifest lacks integer row counts", str(path)
            )
        )
        return {"manifest": str(path)}
    conservation = bronze == silver + quarantine
    if not conservation or data.get("conservation_ok") is False:
        findings.append(
            finding(
                "HG-ETL-CONSERVATION",
                "error",
                f"bronze={bronze} != silver={silver} + quarantine={quarantine}",
                str(path),
            )
        )
    bps = (quarantine * 10_000 / bronze) if bronze else 0.0
    if bps > max_quarantine_bps:
        findings.append(
            finding(
                "HG-ETL-QUARANTINE-BPS",
                "error",
                f"quarantine {bps:.1f} bps exceeds cap {max_quarantine_bps}",
                str(path),
            )
        )
    return {
        "manifest": str(path),
        "bronze_ingested": bronze,
        "silver_rows": silver,
        "quarantine_rows": quarantine,
        "conservation_ok": conservation,
        "quarantine_bps": round(bps, 4),
    }


def verify_etl(
    baseline: Path,
    candidate: Path,
    *,
    pk: str | None = None,
    manifest: Path | None = None,
    check_idempotency: bool = False,
    max_quarantine_bps: int = 100,
    repo: Path = Path("."),
    sandbox: bool = True,
) -> dict[str, Any]:
    started = time.monotonic()
    findings: list[dict[str, str]] = []
    metrics: dict[str, Any] = {}
    artifacts: list[str] = []
    if pk and not IDENT.match(pk):
        findings.append(finding("HG-ETL-PK-INVALID", "error", f"invalid PK column {pk!r}"))
        pk = None
    missing = [str(p) for p in (baseline, candidate) if not p.exists()]
    if missing:
        findings.extend(
            finding("HG-ETL-MISSING", "error", f"dataset not found: {m}", m) for m in missing
        )
        return build_report(
            layer="etl",
            findings=findings,
            metrics=metrics,
            summary="ETL verifier could not locate inputs",
            started=started,
            repo=repo,
        )

    run_root = repo / ".storage" / "verify-etl" / str(time.time_ns())
    if sandbox:
        base = run_root / "baseline"
        cand = run_root / "candidate"
        base_mode = sandbox_copy(baseline, base)
        cand_mode = sandbox_copy(candidate, cand)
        metrics["sandbox"] = {"baseline": base_mode, "candidate": cand_mode, "root": str(run_root)}
        artifacts.append(str(run_root))
    else:
        base, cand = baseline, candidate
    baseline_digest = tree_digest(base)
    cand_digest = tree_digest(cand)

    if base.is_file() and cand.is_file():
        base_tables = {"dataset.parquet": base}
        cand_tables = {"dataset.parquet": cand}
    else:
        base_tables = discover_tables(base)
        cand_tables = discover_tables(cand)
    table_metrics: dict[str, Any] = {}
    checksums_first: dict[str, tuple[int, int]] = {}
    con = duckdb.connect()
    try:
        for rel in sorted(set(base_tables) - set(cand_tables)):
            findings.append(
                finding("HG-ETL-TABLE-REMOVED", "error", "table missing in candidate", rel)
            )
        for rel in sorted(set(cand_tables) - set(base_tables)):
            findings.append(finding("HG-ETL-TABLE-ADDED", "info", "new table in candidate", rel))
        for rel in sorted(set(base_tables) & set(cand_tables)):
            row_metrics = compare_table(con, rel, base_tables[rel], cand_tables[rel], findings)
            table_metrics[rel] = row_metrics
            checksums_first[rel] = (
                int(row_metrics["candidate_rows"]),
                int(row_metrics["candidate_sum_hash"]),
            )
            duplicates = duplicate_keys(con, cand_tables[rel], pk) if pk else 0
            table_metrics[rel]["pk_duplicates"] = duplicates
            if duplicates:
                findings.append(
                    finding(
                        "HG-ETL-PK-DUPLICATE", "error", f"{duplicates} duplicate {pk} keys", rel
                    )
                )
        if check_idempotency:
            rerun = {rel: checksum(con, cand_tables[rel]) for rel in sorted(checksums_first)}
            idempotent = rerun == checksums_first and tree_digest(cand) == cand_digest
            metrics["idempotent"] = idempotent
            if not idempotent:
                findings.append(
                    finding(
                        "HG-ETL-NON-IDEMPOTENT",
                        "error",
                        "second pass produced a different checksum",
                    )
                )
    finally:
        con.close()

    metrics["tables"] = table_metrics
    metrics["table_count"] = len(cand_tables)
    if manifest:
        if manifest.exists():
            metrics["manifest_check"] = check_manifest(manifest, max_quarantine_bps, findings)
        else:
            findings.append(
                finding("HG-ETL-MANIFEST-MISSING", "error", "manifest not found", str(manifest))
            )

    if tree_digest(base) != baseline_digest:
        findings.append(
            finding("HG-ETL-BASELINE-MUTATED", "error", "sandbox baseline changed during verify")
        )
    metrics["baseline_digest"] = baseline_digest
    metrics["candidate_digest"] = cand_digest
    errors = sum(1 for f in findings if f["severity"] == "error")
    return build_report(
        layer="etl",
        findings=findings,
        metrics=flatten_metrics(metrics),
        summary=(
            f"ETL verify: tables={len(cand_tables)} findings={len(findings)} errors={errors} "
            f"sandbox={sandbox}"
        ),
        started=started,
        repo=repo,
        artifacts=artifacts,
    )


def conservation(silver: Path, quarantine: Path) -> dict[str, int]:
    """Count Silver/Quarantine rows and unredacted secrets (fail-closed, read-only)."""
    missing = [str(p) for p in (silver, quarantine) if not p.exists()]
    if missing:
        raise FileNotFoundError(f"dataset not found: {', '.join(missing)}")
    with duckdb.connect() as con:
        counts = {
            "silver_rows": int(
                con.execute("SELECT COUNT(*) FROM read_parquet(?)", [str(silver)]).fetchone()[0]
            ),
            "quarantine_rows": int(
                con.execute("SELECT COUNT(*) FROM read_parquet(?)", [str(quarantine)]).fetchone()[0]
            ),
        }
        leaks = 0
        for path in (silver, quarantine):
            strings = [c for c, t in describe(con, path).items() if "VARCHAR" in t.upper()]
            leaks += secret_hits(con, path, strings)
        counts["leaks"] = leaks
    return counts


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="hkit ETL verifier (verify/2)")
    parser.add_argument("--baseline", type=Path)
    parser.add_argument("--candidate", type=Path)
    parser.add_argument("--pk")
    parser.add_argument("--manifest", type=Path)
    parser.add_argument("--check-idempotency", action="store_true")
    parser.add_argument("--max-quarantine-bps", type=int, default=100)
    parser.add_argument("--no-sandbox", action="store_true")
    parser.add_argument("--out", type=Path)
    parser.add_argument("--repo", type=Path, default=Path("."))
    commands = parser.add_subparsers(dest="command")
    cons = commands.add_parser(
        "conservation", help="count Silver/Quarantine rows and leaks as compact JSON"
    )
    cons.add_argument("--silver", type=Path, required=True)
    cons.add_argument("--quarantine", type=Path, required=True)
    cons.add_argument("--json", action="store_true", help="emit JSON (the only output format)")
    args = parser.parse_args(argv)
    if args.command == "conservation":
        try:
            counts = conservation(args.silver, args.quarantine)
        except (OSError, ValueError, duckdb.Error) as exc:
            print(f"conservation: {exc}", file=sys.stderr)
            return 2
        print(json.dumps(counts, separators=(",", ":")))
        return 1 if counts["leaks"] else 0
    if not args.baseline or not args.candidate:
        parser.error("--baseline and --candidate are required (or use the conservation subcommand)")
    report = verify_etl(
        args.baseline,
        args.candidate,
        pk=args.pk,
        manifest=args.manifest,
        check_idempotency=args.check_idempotency,
        max_quarantine_bps=args.max_quarantine_bps,
        repo=args.repo,
        sandbox=not args.no_sandbox,
    )
    target = write_report(report, args.out, args.repo)
    print_verdict(report, target)
    return exit_code(report)


if __name__ == "__main__":
    raise SystemExit(main())
