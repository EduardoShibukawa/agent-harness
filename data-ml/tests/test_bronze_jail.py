"""SPEC-H12 T01: OS-level Bronze jail for the Medallion ETL."""

from __future__ import annotations

import json
import os
import sqlite3
import subprocess
import sys
from pathlib import Path

import pytest

from hkit_data import evidence
from hkit_data.bronze_jail import _sandboxed, enter_jail, jail_profile, jail_roots
from hkit_data.medallion import BronzeConfig, run_medallion

_DARWIN = pytest.mark.skipif(sys.platform != "darwin", reason="sandbox-exec is macOS-only")
_NESTED = pytest.mark.skipif(
    sys.platform == "darwin" and _sandboxed(),
    reason="HG-BRONZE-OS-NESTED: needs an unsandboxed run (owner shell); "
    "hkit verify fails if bronze_jail changed",
)

_PROBE = """\
import sqlite3, subprocess, sys
from pathlib import Path
mode, target = sys.argv[1], sys.argv[2]
if mode == "write_file":
    Path(target).write_text("blocked")
elif mode == "mkdir":
    (Path(target) / "newdir").mkdir()
elif mode == "rename":
    Path(target).rename(target + ".moved")
elif mode == "unlink":
    Path(target).unlink()
elif mode == "read":
    assert Path(target).read_text() == "hello"
elif mode == "sqlite":
    con = sqlite3.connect("file:" + target + "?mode=ro", uri=True)
    assert con.execute("select count(*) from t").fetchone()[0] == 1
    con.close()
elif mode == "git":
    r = subprocess.run(["git", "-C", target, "log", "-1"], capture_output=True, text=True)
    assert r.returncode == 0, r.stderr
elif mode == "out_write":
    p = Path(target) / "out.txt"
    p.write_text("ok")
    assert p.read_text() == "ok"
else:
    raise SystemExit("unknown probe")
"""


def _cfg(tmp_path: Path, **overrides: object) -> BronzeConfig:
    """A BronzeConfig whose every Bronze path is under tmp_path."""
    fields: dict[str, object] = {
        "feedback_ledger_path": tmp_path / "repo/harness/governance/feedback_ledger.jsonl",
        "governance_dir": tmp_path / "repo/harness/governance",
        "alti_repo_dir": tmp_path / "repo",
        "opencode_db_path": tmp_path / ".local/share/opencode/opencode.db",
        "claude_projects_dir": tmp_path / ".claude/projects",
        "agy_brain_dir": tmp_path / ".gemini/antigravity-cli/brain",
        "pi_sessions_dir": tmp_path / ".pi/agent/sessions",
        "hkit_storage_dir": tmp_path / ".storage",
        "output_dir": tmp_path / ".storage/medallion",
        "project_name": "t",
        "project_filter": None,
        "all_projects": True,
    }
    fields.update(overrides)
    return BronzeConfig(**fields)


@_DARWIN
@_NESTED
# SPEC-H12:AC-1
def test_ac1_profile_applied_by_sandbox_exec(tmp_path: Path) -> None:
    root_dir = tmp_path / "bronze-root"
    root_dir.mkdir()
    read_file = root_dir / "read.txt"
    read_file.write_text("hello")
    rename_file = root_dir / "rename.txt"
    rename_file.write_text("rename")
    unlink_file = root_dir / "unlink.txt"
    unlink_file.write_text("unlink")

    db_dir = tmp_path / "db"
    db_dir.mkdir()
    db_clean = db_dir / "clean.db"
    con = sqlite3.connect(db_clean)
    con.execute("pragma journal_mode=WAL")
    con.execute("create table t (x int)")
    con.execute("insert into t values (1)")
    con.commit()
    con.close()
    assert not db_clean.with_name("clean.db-wal").exists()

    db_wal = db_dir / "wal.db"
    wal_con = sqlite3.connect(db_wal)
    wal_con.execute("pragma journal_mode=WAL")
    wal_con.execute("create table t (x int)")
    wal_con.execute("insert into t values (1)")
    wal_con.commit()
    assert db_wal.with_name("wal.db-shm").exists()
    assert db_wal.with_name("wal.db-wal").exists()

    repo = tmp_path / "repo"
    repo.mkdir()
    git_env = {
        **os.environ,
        "HOME": str(tmp_path),
        "GIT_AUTHOR_NAME": "t",
        "GIT_AUTHOR_EMAIL": "t@example.net",
        "GIT_COMMITTER_NAME": "t",
        "GIT_COMMITTER_EMAIL": "t@example.net",
    }
    subprocess.run(["git", "init", "-q", str(repo)], check=True, env=git_env)
    (repo / "f.txt").write_text("x")
    subprocess.run(["git", "-C", str(repo), "add", "f.txt"], check=True, env=git_env)
    subprocess.run(["git", "-C", str(repo), "commit", "-qm", "init"], check=True, env=git_env)

    out_dir = tmp_path / ".storage/medallion"
    out_dir.mkdir(parents=True)
    script = tmp_path / "probe.py"
    script.write_text(_PROBE)
    profile = jail_profile([root_dir, db_dir, repo], db_clean, out_dir)

    cases = [
        ("write_file", str(root_dir / "blocked.txt"), False),
        ("mkdir", str(root_dir), False),
        ("rename", str(rename_file), False),
        ("unlink", str(unlink_file), False),
        ("read", str(read_file), True),
        ("sqlite", str(db_clean), True),
        ("sqlite", str(db_wal), True),
        ("git", str(repo), True),
        ("out_write", str(out_dir), True),
    ]
    probe_env = {**os.environ, "HOME": str(tmp_path)}
    for mode, target, allowed in cases:
        proc = subprocess.run(
            ["/usr/bin/sandbox-exec", "-p", profile, sys.executable, str(script), mode, target],
            env=probe_env,
            capture_output=True,
            text=True,
            check=False,
        )
        if allowed:
            assert proc.returncode == 0, f"{mode}: {proc.stderr}"
        else:
            assert proc.returncode != 0, f"{mode}: write unexpectedly succeeded"
            assert "PermissionError" in proc.stderr, f"{mode}: {proc.stderr}"
    wal_con.close()


# SPEC-H12:AC-1
def test_ac1_profile_shape_and_validation(tmp_path: Path) -> None:
    db = tmp_path / "db/opencode.db"
    out = tmp_path / "out/projects/t"
    roots = [tmp_path / "r1", tmp_path / "r2"]
    real_db, real_out = os.path.realpath(db), os.path.realpath(out)
    expected = "\n".join(
        [
            "(version 1)",
            "(allow default)",
            f'(deny file-write* (subpath "{roots[0]}") (subpath "{roots[1]}"))',
            f'(allow file-write* (literal "{real_db}-shm") (literal "{real_db}-wal"))',
            f'(allow file-write* (subpath "{real_out}"))',
        ]
    )
    assert jail_profile(roots, db, out) == expected
    assert len(expected.splitlines()) == 5

    for bad_roots, bad_out in (
        ([], out),
        ([tmp_path / 'r"1'], out),
        (roots, tmp_path / "r1"),
        (roots, tmp_path / "r1/child"),
        ([tmp_path / "r1/child"], tmp_path / "r1"),
    ):
        with pytest.raises(ValueError):
            jail_profile(bad_roots, db, bad_out)
    for bad in ('a"b', "a\\b", "a\nb"):
        with pytest.raises(ValueError):
            jail_profile([tmp_path / bad], db, out)
    with pytest.raises(ValueError):
        jail_profile(roots, db, tmp_path / 'o"x')


# SPEC-H12:AC-1
def test_ac1_jail_roots_collects_all_sources(tmp_path: Path) -> None:
    db_dir = tmp_path / "odb"
    db_dir.mkdir()
    db_real = db_dir / "real.db"
    db_real.write_text("db")
    link_dir = tmp_path / "links"
    link_dir.mkdir()
    db_link = link_dir / "opencode.db"
    db_link.symlink_to(db_real)

    repo = tmp_path / "repo"
    (repo / ".git").mkdir(parents=True)
    ledger = repo / "harness/governance/feedback_ledger.jsonl"
    ledger.parent.mkdir(parents=True)
    ledger.write_text("{}\n")
    (repo / "harness.yaml").write_text("protected_paths:\n  - data/\n")
    cfg = _cfg(
        tmp_path,
        alti_repo_dir=repo,
        opencode_db_path=db_link,
        feedback_ledger_path=ledger,
        governance_dir=ledger.parent,
    )
    roots = jail_roots(cfg)
    expected = [
        cfg.claude_projects_dir,
        cfg.agy_brain_dir,
        cfg.pi_sessions_dir,
        link_dir,
        db_dir,
        ledger,
        ledger.parent,
        repo / ".git",
        repo / "data",
        *[Path(p) for p in evidence.DEFAULT_PROTECTED_PATHS if Path(p).is_absolute()],
    ]
    for path in expected:
        assert Path(os.path.realpath(path)) in roots, path
    assert roots == sorted(set(roots))

    wt_repo = tmp_path / "worktree"
    wt_repo.mkdir()
    git_dir = tmp_path / "worktree-gitdir"
    git_dir.mkdir()
    common = tmp_path / "common-dir"
    common.mkdir()
    (git_dir / "commondir").write_text("../common-dir\n")
    (wt_repo / ".git").write_text("gitdir: ../worktree-gitdir\n")
    wt_roots = jail_roots(_cfg(tmp_path, alti_repo_dir=wt_repo))
    assert Path(os.path.realpath(git_dir)) in wt_roots
    assert Path(os.path.realpath(common)) in wt_roots

    (wt_repo / ".git").write_text("not a gitdir file\n")
    assert Path(os.path.realpath(common)) not in jail_roots(_cfg(tmp_path, alti_repo_dir=wt_repo))


# SPEC-H12:AC-1
def test_ac1_jail_roots_rejects_escaping_relative_entries(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    cfg = _cfg(
        tmp_path,
        alti_repo_dir=repo,
        feedback_ledger_path=repo / "ledger.jsonl",
        governance_dir=repo / "gov",
    )
    for entry in ("..", "../escape", "."):
        (repo / "harness.yaml").write_text(f'protected_paths:\n  - "{entry}"\n')
        with pytest.raises(ValueError):
            jail_roots(cfg)
    (repo / "harness.yaml").write_text("protected_paths:\n  - ..foo\n")
    assert Path(os.path.realpath(repo / "..foo")) in jail_roots(cfg)


@_DARWIN
@_NESTED
# SPEC-H12:AC-2
def test_ac2_cli_reexecs_under_sandbox_exec(tmp_path: Path) -> None:
    repo = tmp_path / "repo"
    repo.mkdir()
    storage = tmp_path / ".storage"
    out = storage / "medallion"
    env = {k: v for k, v in os.environ.items() if k != "HKIT_BRONZE_JAIL"}
    env["HOME"] = str(tmp_path)

    def run(out_dir: Path, extra: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [
                sys.executable,
                "-m",
                "hkit_data.medallion",
                "run",
                "--project-name",
                "t",
                "--repo-dir",
                str(repo),
                "--out-dir",
                str(out_dir),
                "--hkit-storage",
                str(storage),
            ],
            env={**env, **(extra or {})},
            capture_output=True,
            text=True,
            check=False,
        )

    ok = run(out)
    assert ok.returncode == 0, ok.stderr
    manifest = json.loads((out / "projects/t/manifest.json").read_text())
    assert manifest["bronze_jail"] == "sandbox-exec"

    bad_out = tmp_path / ".claude/projects/x"
    bad = run(bad_out)
    assert bad.returncode == 2, bad.stderr
    assert bad.stderr.startswith("HG-BRONZE-JAIL")
    assert not bad_out.exists()

    foreign = run(out, {"HKIT_BRONZE_JAIL": "x"})
    assert foreign.returncode == 2, foreign.stderr
    assert foreign.stderr.startswith("HG-BRONZE-JAIL")


# SPEC-H12:AC-2
def test_ac2_enter_jail_fails_closed(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    cfg = _cfg(tmp_path)
    with pytest.raises(SystemExit) as missing:
        enter_jail(cfg, ["run"], platform="darwin", sandbox_exec=tmp_path / "missing", environ={})
    assert missing.value.code == 2
    assert capsys.readouterr().err.startswith("HG-BRONZE-JAIL")
    with pytest.raises(SystemExit) as foreign:
        enter_jail(cfg, ["run"], platform="darwin", environ={"HKIT_BRONZE_JAIL": "x"})
    assert foreign.value.code == 2
    assert capsys.readouterr().err.startswith("HG-BRONZE-JAIL")


# SPEC-H12:AC-3
def test_ac3_unavailable_and_inprocess_none(
    tmp_path: Path, capsys: pytest.CaptureFixture[str]
) -> None:
    cfg = _cfg(tmp_path)
    assert enter_jail(cfg, ["run"], platform="linux") == "unavailable"
    assert (
        capsys.readouterr().err.strip()
        == "HG-BRONZE-JAIL unavailable: sandbox-exec is macOS-only; running unjailed"
    )
    (tmp_path / "repo").mkdir(parents=True, exist_ok=True)
    run_medallion(cfg)
    manifest = json.loads((cfg.output_dir / "projects/t/manifest.json").read_text())
    assert manifest["bronze_jail"] == "none"
