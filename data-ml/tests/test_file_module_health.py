"""SPEC-H23: Gold module health keys on files touched by fix commits only."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

import duckdb
import jsonschema

from hkit_data.medallion import BronzeConfig, run_medallion
from hkit_data.reporting import build_module_health

_SCHEMA = Path(__file__).resolve().parents[2] / "schemas/gold_projections.schema.json"
_SILVER_COLUMNS = (
    "record_id VARCHAR, source_type VARCHAR, session_id VARCHAR, timestamp_utc VARCHAR, "
    "agent VARCHAR, model VARCHAR, title VARCHAR, content_redacted VARCHAR, "
    "error_count INTEGER, thrash_count INTEGER, deny_count INTEGER, "
    "user_correction_count INTEGER, rework_count INTEGER, pain_score INTEGER, "
    "redaction_count INTEGER"
)
_MH_COLUMNS = (
    "module_key",
    "source_type",
    "record_count",
    "total_pain_score",
    "avg_pain_score",
    "total_errors",
    "total_thrash",
    "total_denies",
    "total_user_corrections",
    "total_rework",
    "defect_density",
    "token_tax_index",
)
_TS = "2026-11-27T00:00:00Z"


def _git(repo: Path, *args: str) -> str:
    proc = subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, text=True, check=True
    )
    return proc.stdout.strip()


def _commit(repo: Path, message: str) -> str:
    subprocess.run(
        [
            "git",
            "-C",
            str(repo),
            "-c",
            "user.email=canary@example.com",
            "-c",
            "user.name=Canary",
            "commit",
            "-q",
            "-m",
            message,
        ],
        check=True,
    )
    return _git(repo, "rev-parse", "HEAD")


def _make_repo(root: Path) -> tuple[Path, list[str]]:
    """Build a scratch git repo with tracked files, fix commits and exclusions."""
    repo = root / "repo"
    repo.mkdir()
    subprocess.run(["git", "init", "-q", str(repo)], check=True)
    for name in ("a.py", "b.py", "gone.py"):
        (repo / name).write_text("x = 1\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "a.py", "b.py", "gone.py"], check=True)
    _commit(repo, "feat: init")

    fixes = []
    (repo / "a.py").write_text("x = 2\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "a.py"], check=True)
    fixes.append(_commit(repo, "fix: a"))
    (repo / "a.py").write_text("x = 3\n", encoding="utf-8")
    (repo / "b.py").write_text("y = 2\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "a.py", "b.py"], check=True)
    fixes.append(_commit(repo, "fix: a and b"))
    (repo / "gone.py").write_text("g = 1\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "gone.py"], check=True)
    fixes.append(_commit(repo, "fix: gone"))
    (repo / "gone.py").unlink()
    subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
    _commit(repo, "chore: drop gone")
    for i in range(26):
        (repo / f"s{i:02d}.py").write_text("s = 1\n", encoding="utf-8")
    subprocess.run(["git", "-C", str(repo), "add", "-A"], check=True)
    fixes.append(_commit(repo, "fix: sweep"))
    return repo, fixes


def _fix_row(sha: str) -> tuple[object, ...]:
    return (
        f"git:{sha[:12]}",
        "git_commit",
        "s",
        _TS,
        "git",
        "commit",
        "fix",
        "fix",
        0,
        0,
        0,
        0,
        1,
        9,
        0,
    )


def _session_row() -> tuple[object, ...]:
    return (
        "oc:1",
        "opencode_session",
        "s1",
        _TS,
        "claude",
        "m",
        "t",
        "dir=/x/wt outcome=x",
        0,
        0,
        0,
        0,
        0,
        50,
        0,
    )


def _write_silver(path: Path, rows: list[tuple[object, ...]]) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    with duckdb.connect() as conn:
        conn.execute(f"CREATE TABLE silver ({_SILVER_COLUMNS})")
        conn.executemany(f"INSERT INTO silver VALUES ({', '.join(['?'] * len(rows[0]))})", rows)
        conn.execute(f"COPY silver TO '{path.as_posix()}' (FORMAT PARQUET)")
    return path


# SPEC-H23:AC-1
def test_module_health_keys_on_files_and_empty_without_git(tmp_path: Path) -> None:
    repo, fixes = _make_repo(tmp_path)
    silver = _write_silver(
        tmp_path / "silver.parquet", [*(_fix_row(sha) for sha in fixes), _session_row()]
    )
    out = tmp_path / "out"
    stats = build_module_health(silver, out, repo)
    parquet = out / "gold/module_health.parquet"
    assert stats["rows"] == 2
    with duckdb.connect() as conn:
        rows = conn.execute(
            f"SELECT module_key, source_type, record_count, total_rework "
            f"FROM read_parquet('{parquet.as_posix()}')"
        ).fetchall()
    by_module = {r[0]: r for r in rows}
    assert set(by_module) == {"a.py", "b.py"}
    assert by_module["a.py"][1] == "git_commit" and by_module["a.py"][2] == 2
    assert by_module["a.py"][3] == 2
    assert by_module["b.py"][2] == 1

    no_git = tmp_path / "no-git"
    no_git.mkdir()
    empty_out = tmp_path / "empty"
    build_module_health(silver, empty_out, no_git)
    empty_path = empty_out / "gold/module_health.parquet"
    assert empty_path.exists()
    with duckdb.connect() as conn:
        assert (
            conn.execute(
                f"SELECT COUNT(*) FROM read_parquet('{empty_path.as_posix()}')"
            ).fetchone()[0]
            == 0
        )
        assert [
            d[0]
            for d in conn.execute(
                f"DESCRIBE SELECT * FROM read_parquet('{empty_path.as_posix()}')"
            ).fetchall()
        ] == list(_MH_COLUMNS)


# SPEC-H23:AC-2
def test_run_medallion_projects_only_tracked_files(tmp_path: Path) -> None:
    repo, _ = _make_repo(tmp_path)
    cfg = BronzeConfig(
        feedback_ledger_path=tmp_path / "missing-ledger.jsonl",
        governance_dir=tmp_path / "missing-gov",
        alti_repo_dir=repo,
        opencode_db_path=tmp_path / "missing.db",
        claude_projects_dir=tmp_path / "missing-claude",
        agy_brain_dir=tmp_path / "missing-agy",
        pi_sessions_dir=tmp_path / "missing-pi",
        hkit_storage_dir=None,
        output_dir=tmp_path / "out",
    )
    run_medallion(cfg)
    tracked = set(_git(repo, "ls-files").splitlines())
    data = json.loads((cfg.output_dir / "gold/module_health_top.json").read_text(encoding="utf-8"))
    assert data["rows"]
    assert all(row["module"] in tracked for row in data["rows"])
    jsonschema.validate(data, json.loads(_SCHEMA.read_text(encoding="utf-8")))
