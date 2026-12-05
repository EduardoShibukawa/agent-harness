import json
import sys
from pathlib import Path

import pytest

from gauntlet.config import ConfigError, load
from gauntlet.loop import execute
from gauntlet.store import RunStore, read_json

PLAN_ADAPTER = Path(__file__).parent / "fixtures" / "plan_adapter.py"
REVIEW_ADAPTER = Path(__file__).parent / "fixtures" / "guardrail_adapter.py"


def _write_config(tmp_path: Path, **extra) -> Path:
    cfg = {
        "version": 1,
        "task": "tarefa",
        "verify": {"commands": ["true"]},
        "limits": {"max_rounds": 2, "timeout_seconds": 10, "budget_usd": 2.0},
        "cost": {"spent_usd": 0.0, "per_round_usd": 0.0},
    }
    cfg.update(extra)
    p = tmp_path / "gauntlet.yaml"
    p.write_text(json.dumps(cfg), encoding="utf-8")
    return p


def test_config_mode_defaults_to_loop(tmp_path):
    cfg = load(_write_config(tmp_path))
    assert cfg.mode == "loop"
    assert cfg.plan["enabled"] is False
    assert cfg.best_of_n["enabled"] is False


def test_config_rejects_invalid_mode(tmp_path):
    with pytest.raises(ConfigError):
        load(_write_config(tmp_path, mode="swarm"))


def test_council_loop_enables_plan(tmp_path):
    cfg = load(_write_config(tmp_path, mode="council_loop"))
    assert cfg.mode == "council_loop"
    assert cfg.plan["enabled"] is True


def test_single_mode_forces_single_round_no_review_plan(tmp_path):
    cfg = load(
        _write_config(
            tmp_path,
            mode="single",
            review={"enabled": True},
            plan={"enabled": True},
        )
    )
    assert cfg.mode == "single"
    assert cfg.limits["max_rounds"] == 1
    assert cfg.review["enabled"] is False
    assert cfg.plan["enabled"] is False


def test_plan_stage_writes_plan_json(tmp_path):
    cfg = load(
        _write_config(
            tmp_path,
            mode="council_loop",
            plan={"enabled": True, "adapter": f'{sys.executable} "{PLAN_ADAPTER}"'},
            run_dir=str(tmp_path / "runs"),
        )
    )
    store = RunStore(cfg.run_dir, "run-plan")
    code, decision = execute(cfg, store)
    assert code == 0
    assert decision["mode"] == "council_loop"
    plan = read_json(store.path / "plan.json")
    assert plan is not None
    assert plan["status"] == "OK"
    assert plan["synthesis"]
    assert "## Plan" in (store.path / "summary.md").read_text(encoding="utf-8")


def test_best_of_n_picks_winner_and_persists_attempts(tmp_path):
    marker = tmp_path / "count.txt"
    # builder fails on first attempt's first round, passes on later attempt by writing marker
    builder = tmp_path / "builder.py"
    builder.write_text(
        "\n".join(
            [
                "import os, pathlib",
                f"marker = pathlib.Path({json.dumps(str(marker))})",
                "n = int(marker.read_text()) if marker.exists() else 0",
                "marker.write_text(str(n+1))",
                "if n == 0:",
                "    raise SystemExit(2)",
                "open('ok.txt','w').write('ok')",
            ]
        ),
        encoding="utf-8",
    )
    cfg = load(
        _write_config(
            tmp_path,
            builder={"command": f"{sys.executable} {builder}", "repo": str(tmp_path)},
            verify={"commands": [f"test -f {tmp_path / 'ok.txt'}"]},
            best_of_n={"enabled": True, "n": 2, "max_attempts": 3},
            limits={"max_rounds": 2, "timeout_seconds": 10, "budget_usd": 5.0},
            run_dir=str(tmp_path / "runs"),
        )
    )
    store = RunStore(cfg.run_dir, "run-bon")
    code, decision = execute(cfg, store)
    assert decision["best_of_n"]["enabled"] is True
    assert len(decision["best_of_n"]["attempts"]) == 2
    assert decision["best_of_n"]["winner_attempt"] in (1, 2)
    assert (store.path / "best_of_n.json").exists()
    assert (store.path / "attempts" / "attempt-1" / "decision.json").exists()
    assert (store.path / "attempts" / "attempt-2" / "decision.json").exists()
    # winner is the PASS attempt
    assert decision["outcome"] == "PASS"
    assert code == 0
