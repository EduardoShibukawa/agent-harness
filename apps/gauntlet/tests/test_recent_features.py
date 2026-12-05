import json
import subprocess
from pathlib import Path

from gauntlet.cli import main
from gauntlet.config import load
from gauntlet.loop import execute
from gauntlet.store import RunStore, read_json, read_rounds


def _write_cfg(tmp_path: Path, data: dict) -> Path:
    p = tmp_path / "g.yaml"
    p.write_text(json.dumps(data), encoding="utf-8")
    return p


def _git(repo: Path, *args: str) -> None:
    r = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=False)
    assert r.returncode == 0, r.stderr or r.stdout


def _init_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "g@example.test")
    _git(repo, "config", "user.name", "G")
    (repo / "a.py").write_text("x=1\n", encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "init")
    return repo


def test_best_of_n_copy_isolation_records_cleanup(tmp_path):
    repo = _init_repo(tmp_path)
    builder = tmp_path / "b.py"
    builder.write_text(
        "from pathlib import Path\nPath('a.py').write_text('x=2\\n')\n",
        encoding="utf-8",
    )
    cfg = load(
        _write_cfg(
            tmp_path,
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "builder": {
                    "repo": str(repo),
                    "command": f"{__import__('sys').executable} {builder}",
                },
                "best_of_n": {"enabled": True, "n": 2, "max_attempts": 2, "isolation": "copy"},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 5.0},
                "cost": {"spent_usd": 0.0, "per_round_usd": 0.0},
                "run_dir": str(tmp_path / "runs"),
            },
        )
    )
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 0
    assert decision["outcome"] == "PASS"
    bon = read_json(store.path / "best_of_n.json")
    assert bon["isolation"] == "copy"
    assert all(a["cleanup_done"] for a in bon["attempts"])
    assert all(a["workdir"] for a in bon["attempts"])
    assert (repo / "a.py").read_text(encoding="utf-8") == "x=1\n"


def test_best_of_n_isolated_workdir_compat(tmp_path):
    repo = _init_repo(tmp_path)
    cfg = load(
        _write_cfg(
            tmp_path,
            {
                "version": 1,
                "task": "t",
                "verify": {"commands": ["true"]},
                "builder": {"repo": str(repo)},
                "best_of_n": {"enabled": True, "n": 1, "max_attempts": 1, "isolated_workdir": True},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 1.0},
                "run_dir": str(tmp_path / "runs"),
            },
        )
    )
    assert cfg.best_of_n["isolated_workdir"] is True
    assert cfg.best_of_n["isolation"] == "copy"


def test_best_of_n_worktree_fail_closed_when_not_git(tmp_path, monkeypatch):
    repo = tmp_path / "notgit"
    repo.mkdir()
    (repo / "a.py").write_text("x=1\n", encoding="utf-8")
    cfg = load(
        _write_cfg(
            tmp_path,
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "builder": {"repo": str(repo)},
                "best_of_n": {"enabled": True, "n": 2, "max_attempts": 2, "isolation": "worktree"},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 5.0},
                "cost": {"spent_usd": 0.0, "per_round_usd": 0.0},
                "run_dir": str(tmp_path / "runs"),
            },
        )
    )
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 1
    assert decision["outcome"] == "ESCALATE"
    bon = read_json(store.path / "best_of_n.json")
    assert bon["isolation"] == "worktree"
    assert any(a["reason_code"] == "ISOLATION_FAILED" for a in bon["attempts"])
    assert all("isolation_error" in a for a in bon["attempts"])


def test_flaky_detection_in_self_eval_and_replay(tmp_path, capsys):
    repo = _init_repo(tmp_path)
    builder = tmp_path / "builder.py"
    builder.write_text(
        "from pathlib import Path\n"
        "p=Path('state.txt')\n"
        "n=int(p.read_text()) if p.exists() else 0\n"
        "n+=1\n"
        "p.write_text(str(n))\n"
        "if n>=2:\n"
        "    Path('ok').write_text('1')\n",
        encoding="utf-8",
    )
    check = "python -c \"import pathlib,sys; sys.exit(0 if pathlib.Path('ok').exists() else 1)\""
    cfg = load(
        _write_cfg(
            tmp_path,
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["state.txt", "ok"], "max_files": 5},
                "verify": {"commands": [check]},
                "builder": {
                    "repo": str(repo),
                    "command": f"{__import__('sys').executable} {builder}",
                    "fix_command": f"{__import__('sys').executable} {builder}",
                },
                "limits": {"max_rounds": 2, "timeout_seconds": 20, "budget_usd": 2.0},
                "run_dir": str(tmp_path / "runs"),
            },
        )
    )
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 0
    assert decision["outcome"] == "PASS"
    rounds = read_rounds(store.path)
    last_se = rounds[-1]["self_eval"]
    assert last_se["stability"]["flaky_count"] >= 1
    assert "flaky_checks" in last_se["risk_signals"]
    assert last_se["recommendation"] == "CONTINUE"
    capsys.readouterr()
    assert main(["replay", "--run-dir", str(tmp_path / "runs"), "--run-id", "r1", "--json"]) == 0
    replay = json.loads(capsys.readouterr().out)
    assert any(r["self_eval"].get("flaky_checks") for r in replay["rounds"])


def test_fail_on_pending_approval_flags(tmp_path, capsys):
    cfg_path = _write_cfg(
        tmp_path,
        {
            "version": 1,
            "task": "t",
            "verify": {"commands": ["false"]},
            "limits": {"max_rounds": 1, "timeout_seconds": 10, "budget_usd": 1.0},
            "run_dir": str(tmp_path / "runs"),
        },
    )
    assert main(["run", "--config", str(cfg_path), "--run-id", "r1"]) == 1
    capsys.readouterr()
    # default: no gate
    assert main(["status", "--run-dir", str(tmp_path / "runs"), "--run-id", "r1", "--json"]) == 0
    capsys.readouterr()
    # with gate: pending approval fails
    assert (
        main(
            [
                "status",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--json",
                "--fail-on-pending-approval",
            ]
        )
        == 1
    )
    capsys.readouterr()
    assert (
        main(
            [
                "report",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--format",
                "json",
                "--fail-on-pending-approval",
            ]
        )
        == 1
    )
    capsys.readouterr()
    assert (
        main(
            [
                "replay",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--json",
                "--fail-on-pending-approval",
            ]
        )
        == 1
    )
    capsys.readouterr()
    # approve then gate passes
    assert main(["approve", "--run-dir", str(tmp_path / "runs"), "--run-id", "r1", "--json"]) == 0
    capsys.readouterr()
    assert (
        main(
            [
                "status",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--json",
                "--fail-on-pending-approval",
            ]
        )
        == 0
    )
