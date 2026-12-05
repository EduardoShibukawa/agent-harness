import json

from gauntlet.cli import main
from gauntlet.config import load
from gauntlet.loop import execute
from gauntlet.store import RunStore, read_json


def _cfg(tmp_path, **extra):
    cfg = {
        "version": 1,
        "task": "t",
        "verify": {"commands": ["true"]},
        "limits": {"max_rounds": 1, "timeout_seconds": 10, "budget_usd": 1.0},
        "cost": {"spent_usd": 0.1, "per_round_usd": 0.05},
        "run_dir": str(tmp_path / "runs"),
    }
    cfg.update(extra)
    p = tmp_path / "g.yaml"
    p.write_text(json.dumps(cfg), encoding="utf-8")
    return load(p)


def test_self_eval_written_per_round(tmp_path):
    cfg = _cfg(tmp_path)
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 0
    se = read_json(store.path / "self_eval.json")
    assert se is not None
    assert se["converged"] is True
    assert se["checks"]["pass_rate"] == 1.0
    assert "score" in se
    assert (store.path / "rounds" / "round-1" / "self_eval.json").exists()


def test_memory_command_aggregates(tmp_path, capsys):
    cfg_path = tmp_path / "g.yaml"
    cfg_path.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "verify": {"commands": ["true"]},
                "limits": {"max_rounds": 1, "timeout_seconds": 10, "budget_usd": 1.0},
                "run_dir": str(tmp_path / "runs"),
            }
        ),
        encoding="utf-8",
    )
    assert main(["run", "--config", str(cfg_path)]) == 0
    capsys.readouterr()
    assert main(["memory", "--run-dir", str(tmp_path / "runs"), "--json"]) == 0
    agg = json.loads(capsys.readouterr().out)
    assert agg["total_runs"] == 1
    assert agg["pass_rate"] == 1.0
    assert agg["outcomes"].get("PASS") == 1


def test_policy_max_critical_findings_escalates(tmp_path, monkeypatch):
    from pathlib import Path as P

    adapter = P(__file__).parent / "fixtures" / "guardrail_adapter.py"
    monkeypatch.setenv("GAUNTLET_TEST_VERDICT", "BLOCK")
    cfg = _cfg(
        tmp_path,
        review={
            "enabled": True,
            "reviewers": ["security"],
            "adapter": f'python "{adapter}" {{reviewer}}',
            "timeout_seconds": 10,
        },
        policies={"require_clean_scope": True, "max_critical_findings": 0, "auto_merge": False},
    )
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 1
    assert decision["outcome"] == "ESCALATE"
    assert decision["policies"]["auto_merge"] is False
    assert decision["policies"]["sensitive_action_required"] is True


def test_mode_auto_selects_and_persists_reason(tmp_path):
    cfg = _cfg(tmp_path, mode="auto")
    store = RunStore(cfg.run_dir, "r1")
    code, decision = execute(cfg, store)
    assert code == 0
    assert decision["mode_requested"] == "auto"
    assert decision["mode_selected"] in {"single", "loop", "council_loop"}
    assert decision["mode_reason"]
    se = read_json(store.path / "self_eval.json")
    assert se["recommendation"] in {"STOP", "CONTINUE", "FIX", "ESCALATE", "RETRY_DIFFERENT_MODE"}
    assert isinstance(se["notes"], list)


def test_github_report_and_approval_artifact(tmp_path, monkeypatch):
    from pathlib import Path as P

    adapter = P(__file__).parent / "fixtures" / "guardrail_adapter.py"
    monkeypatch.setenv("GAUNTLET_TEST_VERDICT", "BLOCK")
    cfg = _cfg(
        tmp_path,
        review={
            "enabled": True,
            "reviewers": ["security"],
            "adapter": f'python "{adapter}" {{reviewer}}',
            "timeout_seconds": 10,
        },
        policies={"require_clean_scope": True, "max_critical_findings": 0, "auto_merge": False},
    )
    store = RunStore(cfg.run_dir, "r1")
    code, _ = execute(cfg, store)
    assert code == 1
    assert (store.path / "approval.json").exists()
    approval = read_json(store.path / "approval.json")
    assert approval["requires_human_approval"] is True
    assert approval["auto_merge"] is False
    rc = main(
        [
            "report",
            "--run-dir",
            str(tmp_path / "runs"),
            "--run-id",
            "r1",
            "--format",
            "github",
        ]
    )
    assert rc == 0


def test_approval_approve_reject_cli(tmp_path, capsys):
    cfg_path = tmp_path / "g.yaml"
    cfg_path.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "verify": {"commands": ["false"]},
                "limits": {"max_rounds": 1, "timeout_seconds": 10, "budget_usd": 1.0},
                "policies": {
                    "require_clean_scope": True,
                    "max_critical_findings": None,
                    "auto_merge": False,
                },
                "run_dir": str(tmp_path / "runs"),
            }
        ),
        encoding="utf-8",
    )
    assert main(["run", "--config", str(cfg_path), "--run-id", "r1"]) == 1
    capsys.readouterr()
    assert (
        main(
            [
                "approve",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--actor",
                "u",
                "--note",
                "ok",
                "--json",
            ]
        )
        == 0
    )
    out = json.loads(capsys.readouterr().out)
    assert out["status"] == "approved"
    assert out["actor"] == "u"
    assert out["auto_merge"] is False
    assert (
        main(
            [
                "reject",
                "--run-dir",
                str(tmp_path / "runs"),
                "--run-id",
                "r1",
                "--actor",
                "u2",
                "--json",
            ]
        )
        == 0
    )
    out2 = json.loads(capsys.readouterr().out)
    assert out2["status"] == "rejected"


def test_approval_cli_missing_run(tmp_path, capsys):
    rc = main(["approve", "--run-dir", str(tmp_path / "runs"), "--run-id", "nope"])
    assert rc == 2
    err = capsys.readouterr().err
    assert "nao encontrado" in err


def test_cost_command_origin(tmp_path):
    cmd = 'python -c "print(\'{\\"cost\\": 0.42, \\"currency\\": \\"USD\\"}\')"'
    cfg = _cfg(tmp_path, cost={"spent_usd": 0.0, "per_round_usd": 0.0, "command": cmd})
    store = RunStore(cfg.run_dir, "r1")
    code, _ = execute(cfg, store)
    assert code == 0
    cost = read_json(store.path / "cost.json")
    assert cost["origin"] == "command"
    assert cost["spent_usd"] == 0.42
