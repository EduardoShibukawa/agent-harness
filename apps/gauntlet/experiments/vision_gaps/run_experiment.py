#!/usr/bin/env python3
"""Experimento determinístico: lanes/ownership + best-of-N isolado. Sem LLM."""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from io import StringIO
from pathlib import Path

APP_DIR = Path(__file__).resolve().parents[2]
SRC_DIR = APP_DIR / "src"
sys.path.insert(0, str(SRC_DIR))

from gauntlet.cli import main as cli_main  # noqa: E402
from gauntlet.config import load  # noqa: E402
from gauntlet.loop import execute  # noqa: E402
from gauntlet.store import RunStore, read_json, read_rounds  # noqa: E402


def _git(repo: Path, *args: str) -> None:
    p = subprocess.run(["git", *args], cwd=repo, capture_output=True, text=True, check=False)
    if p.returncode != 0:
        raise RuntimeError(p.stderr or p.stdout)


def _mk_repo(root: Path) -> Path:
    repo = root / "repo"
    if repo.exists():
        shutil.rmtree(repo)
    repo.mkdir(parents=True)
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "g@example.test")
    _git(repo, "config", "user.name", "G")
    (repo / "a.py").write_text("def f():\n    return 1\n", encoding="utf-8")
    (repo / "b.py").write_text("def g():\n    return 2\n", encoding="utf-8")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "init")
    return repo


def scenario_lanes(tmp: Path) -> dict:
    repo = _mk_repo(tmp / "lanes")
    # builder modifies b.py but lanes only own a.py -> ownership violation
    builder = tmp / "lanes" / "builder.py"
    builder.write_text(
        "from pathlib import Path\np=Path('b.py')\np.write_text(p.read_text().replace('2','3'))\n",
        encoding="utf-8",
    )
    cfg = tmp / "lanes" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py", "b.py"], "max_files": 5},
                "lanes": [{"name": "lane-a", "paths": ["a.py"], "commands": ["true"]}],
                "verify": {"commands": ["true"]},
                "builder": {"repo": str(repo), "command": f"{sys.executable} {builder}"},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 1.0},
                "run_dir": str(tmp / "lanes" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "lanes1")
    code, decision = execute(config, store)
    lanes = read_json(store.path / "lanes.json") or {}
    return {
        "exit_code": code,
        "outcome": decision.get("outcome"),
        "reason_code": decision.get("reason_code"),
        "lanes_exists": (store.path / "lanes.json").exists(),
        "ownership_ok": lanes.get("ownership_ok"),
        "unowned": lanes.get("unowned_changed_files", []),
        "execution": lanes.get("execution"),
    }


def scenario_isolated_best_of_n(tmp: Path) -> dict:
    repo = _mk_repo(tmp / "bon")
    original = (repo / "a.py").read_text(encoding="utf-8")
    # Builder faz mudança válida; verificamos isolamento e repo original intacto.
    builder = tmp / "bon" / "builder.py"
    builder.write_text(
        "from pathlib import Path\np=Path('a.py')\np.write_text(p.read_text().replace('1','42'))\n",
        encoding="utf-8",
    )
    cfg = tmp / "bon" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "builder": {"repo": str(repo), "command": f"{sys.executable} {builder}"},
                "best_of_n": {"enabled": True, "n": 2, "max_attempts": 2, "isolated_workdir": True},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 5.0},
                "cost": {"spent_usd": 0.0, "per_round_usd": 0.0},
                "run_dir": str(tmp / "bon" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "bon1")
    code, decision = execute(config, store)
    bon = read_json(store.path / "best_of_n.json") or {}
    attempts = bon.get("attempts", [])
    workdirs = [a.get("workdir") for a in attempts]
    workdirs_exist = all(w and Path(w).exists() for w in workdirs)
    cleaned = all(a.get("cleanup_done") for a in attempts)
    original_after = (repo / "a.py").read_text(encoding="utf-8")
    return {
        "exit_code": code,
        "outcome": decision.get("outcome"),
        "best_of_n_exists": (store.path / "best_of_n.json").exists(),
        "isolated_flag": bon.get("isolated_workdir"),
        "attempts": len(attempts),
        "workdirs_recorded": all(bool(w) for w in workdirs),
        "workdirs_exist": workdirs_exist,
        "cleaned": cleaned,
        "original_untouched": original_after == original,
    }


def scenario_replay_self_eval(tmp: Path) -> dict:
    _mk_repo(tmp / "replay")
    cfg = tmp / "replay" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 1.0},
                "cost": {"spent_usd": 0.1, "per_round_usd": 0.05},
                "run_dir": str(tmp / "replay" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "replay1")
    code, _ = execute(config, store)
    from io import StringIO

    from gauntlet.cli import main as cli_main

    buf = StringIO()
    old = sys.stdout
    try:
        sys.stdout = buf
        replay_exit = cli_main(
            [
                "replay",
                "--run-dir",
                str(tmp / "replay" / "runs"),
                "--run-id",
                "replay1",
                "--json",
            ]
        )
    finally:
        sys.stdout = old
    replay = json.loads(buf.getvalue()) if replay_exit == 0 else {}
    rounds = replay.get("rounds", [])
    has_self_eval = bool(rounds) and all(
        r.get("self_eval", {}).get("score") is not None for r in rounds
    )
    has_timing = bool(rounds) and all(r.get("timing") for r in rounds)
    return {
        "exit_code": code,
        "replay_exit": replay_exit,
        "rounds": len(rounds),
        "self_eval_visible": has_self_eval,
        "has_recommendation": bool(rounds)
        and all(r.get("self_eval", {}).get("recommendation") for r in rounds),
        "has_timing": has_timing,
    }


def scenario_approval_workflow(tmp: Path) -> dict:
    from io import StringIO

    from gauntlet.cli import main as cli_main

    _mk_repo(tmp / "approval")
    cfg = tmp / "approval" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["false"]},
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 1.0},
                "run_dir": str(tmp / "approval" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "ap1")
    execute(config, store)
    # CI gate should fail while pending
    buf = StringIO()
    old = sys.stdout
    try:
        sys.stdout = buf
        rc_pending = cli_main(
            [
                "status",
                "--run-dir",
                str(tmp / "approval" / "runs"),
                "--run-id",
                "ap1",
                "--json",
                "--fail-on-pending-approval",
            ]
        )
    finally:
        sys.stdout = old
    buf = StringIO()
    old = sys.stdout
    try:
        sys.stdout = buf
        rc_a = cli_main(
            [
                "approve",
                "--run-dir",
                str(tmp / "approval" / "runs"),
                "--run-id",
                "ap1",
                "--actor",
                "tester",
                "--note",
                "ok",
                "--json",
            ]
        )
    finally:
        sys.stdout = old
    approved = json.loads(buf.getvalue()) if rc_a == 0 else {}
    buf = StringIO()
    old = sys.stdout
    try:
        sys.stdout = buf
        rc_r = cli_main(
            [
                "reject",
                "--run-dir",
                str(tmp / "approval" / "runs"),
                "--run-id",
                "ap1",
                "--actor",
                "tester2",
                "--json",
            ]
        )
    finally:
        sys.stdout = old
    rejected = json.loads(buf.getvalue()) if rc_r == 0 else {}
    return {
        "pending_gate_rc": rc_pending,
        "approve_rc": rc_a,
        "reject_rc": rc_r,
        "approved_status": approved.get("status"),
        "rejected_status": rejected.get("status"),
        "auto_merge": rejected.get("auto_merge"),
        "actor": rejected.get("actor"),
    }


def scenario_cost_command(tmp: Path) -> dict:
    _mk_repo(tmp / "cost")
    cfg = tmp / "cost" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "cost": {
                    "command": (
                        'python -c "print(\'{\\"cost\\": 0.42, \\"currency\\": \\"USD\\"}\')"'
                    )
                },
                "limits": {"max_rounds": 1, "timeout_seconds": 20, "budget_usd": 1.0},
                "run_dir": str(tmp / "cost" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "c1")
    code, _ = execute(config, store)
    cost = read_json(store.path / "cost.json") or {}
    return {"exit_code": code, "origin": cost.get("origin"), "spent_usd": cost.get("spent_usd")}


def scenario_worktree_isolation(tmp: Path) -> dict:
    repo = _mk_repo(tmp / "wt")
    original = (repo / "a.py").read_text(encoding="utf-8")
    builder = tmp / "wt" / "builder.py"
    builder.write_text(
        "from pathlib import Path\np=Path('a.py')\np.write_text(p.read_text().replace('1','42'))\n",
        encoding="utf-8",
    )
    cfg = tmp / "wt" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["a.py"], "max_files": 5},
                "verify": {"commands": ["true"]},
                "builder": {"repo": str(repo), "command": f"{sys.executable} {builder}"},
                "best_of_n": {
                    "enabled": True,
                    "n": 2,
                    "max_attempts": 2,
                    "isolation": "worktree",
                },
                "limits": {"max_rounds": 1, "timeout_seconds": 30, "budget_usd": 5.0},
                "cost": {"spent_usd": 0.0, "per_round_usd": 0.0},
                "run_dir": str(tmp / "wt" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "wt1")
    code, decision = execute(config, store)
    bon = read_json(store.path / "best_of_n.json") or {}
    attempts = bon.get("attempts", [])
    workdirs = [a.get("workdir") for a in attempts]
    cleaned = all(a.get("cleanup_done") for a in attempts)
    workdirs_gone = all((not w) or (not Path(w).exists()) for w in workdirs)
    original_after = (repo / "a.py").read_text(encoding="utf-8")
    return {
        "exit_code": code,
        "outcome": decision.get("outcome"),
        "isolation": bon.get("isolation"),
        "attempts": len(attempts),
        "cleaned": cleaned,
        "workdirs_gone": workdirs_gone,
        "original_untouched": original_after == original,
    }


def scenario_flaky_detection(tmp: Path) -> dict:
    repo = _mk_repo(tmp / "flaky")
    # check flips: round 1 fails (ok missing), round 2 passes (ok exists)
    check = "python -c \"import pathlib,sys; sys.exit(0 if pathlib.Path('ok').exists() else 1)\""
    builder = tmp / "flaky" / "builder.py"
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
    cfg = tmp / "flaky" / "g.yaml"
    cfg.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "scope": {"paths": ["state.txt", "ok"], "max_files": 5},
                "verify": {"commands": [check]},
                "builder": {
                    "repo": str(repo),
                    "command": f"{sys.executable} {builder}",
                    "fix_command": f"{sys.executable} {builder}",
                },
                "limits": {"max_rounds": 2, "timeout_seconds": 20, "budget_usd": 1.0},
                "run_dir": str(tmp / "flaky" / "runs"),
            }
        ),
        encoding="utf-8",
    )
    config = load(cfg)
    store = RunStore(config.run_dir, "flaky1")
    code, decision = execute(config, store)
    rounds = read_rounds(store.path)
    last_round_se = (rounds[-1].get("self_eval") or {}) if rounds else {}
    buf = StringIO()
    old_stdout = sys.stdout
    try:
        sys.stdout = buf
        rc = cli_main(
            [
                "replay",
                "--run-dir",
                str(tmp / "flaky" / "runs"),
                "--run-id",
                "flaky1",
                "--json",
            ]
        )
    finally:
        sys.stdout = old_stdout
    replay = json.loads(buf.getvalue()) if rc == 0 else {}
    replay_flaky = any(
        (r.get("self_eval") or {}).get("flaky_checks") for r in replay.get("rounds", [])
    )
    return {
        "exit_code": code,
        "outcome": decision.get("outcome"),
        "self_eval_flaky": bool((last_round_se.get("stability") or {}).get("flaky_checks")),
        "replay_flaky_visible": replay_flaky,
        "recommendation": last_round_se.get("recommendation"),
    }


def main() -> int:
    tmp = APP_DIR / "experiments" / "vision_gaps" / "results"
    if tmp.exists():
        shutil.rmtree(tmp)
    tmp.mkdir(parents=True)
    lanes = scenario_lanes(tmp)
    bon = scenario_isolated_best_of_n(tmp)
    replay = scenario_replay_self_eval(tmp)
    approval = scenario_approval_workflow(tmp)
    cost_cmd = scenario_cost_command(tmp)
    wt = scenario_worktree_isolation(tmp)
    flaky = scenario_flaky_detection(tmp)
    gates = {
        "lanes_ownership_escalates": lanes["outcome"] == "ESCALATE"
        and lanes["reason_code"] == "LANE_OWNERSHIP_VIOLATION",
        "lanes_artifact_written": lanes["lanes_exists"] and lanes["ownership_ok"] is False,
        "lanes_unowned_reported": "b.py" in lanes["unowned"],
        "lanes_sequential_declared": lanes["execution"] == "sequential",
        "bon_isolated_flag": bon["isolated_flag"] is True,
        "bon_workdirs_recorded": bon["workdirs_recorded"] and bon["cleaned"],
        "bon_original_untouched": bon["original_untouched"],
        "bon_passed": bon["outcome"] == "PASS",
        "replay_self_eval_visible": replay["replay_exit"] == 0 and replay["self_eval_visible"],
        "replay_has_recommendation": replay["has_recommendation"],
        "replay_has_timing": replay.get("has_timing") is True,
        "approval_approve_reject": approval["approve_rc"] == 0
        and approval["reject_rc"] == 0
        and approval["approved_status"] == "approved"
        and approval["rejected_status"] == "rejected"
        and approval["auto_merge"] is False,
        "approval_ci_gate_pending": approval.get("pending_gate_rc") == 1,
        "cost_command_origin": cost_cmd["exit_code"] == 0
        and cost_cmd["origin"] == "command"
        and cost_cmd["spent_usd"] == 0.42,
        "worktree_isolation": wt["outcome"] == "PASS"
        and wt["isolation"] == "worktree"
        and wt["cleaned"]
        and wt["workdirs_gone"]
        and wt["original_untouched"],
        "flaky_detected_in_self_eval": flaky["self_eval_flaky"] is True,
        "flaky_visible_in_replay": flaky["replay_flaky_visible"] is True,
    }
    overall = {"passed": all(gates.values()), "gates": gates}
    payload = {
        "overall": overall,
        "lanes": lanes,
        "best_of_n_isolated": bon,
        "replay": replay,
        "approval": approval,
        "cost_command": cost_cmd,
        "worktree_isolation": wt,
        "flaky_detection": flaky,
    }
    (tmp / "results.json").write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )
    print(f"Vision gaps: GATE={'PASS' if overall['passed'] else 'FAIL'}")
    for k, v in gates.items():
        print(f"- {k}: {v}")
    print(f"Resultados: {tmp / 'results.json'}")
    return 0 if overall["passed"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
