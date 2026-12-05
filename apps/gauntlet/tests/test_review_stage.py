import json
import sys
from pathlib import Path

import pytest

from gauntlet.config import ConfigError, load
from gauntlet.loop import execute
from gauntlet.store import RunStore

# Test-double adapter for guardrail wiring only; NOT the main-flow default
# (which is the real deterministic `gauntlet.reviewers` lenses).
ADAPTER = Path(__file__).parent / "fixtures" / "guardrail_adapter.py"


def _base_config(tmp_path: Path, **review):
    cfg = {
        "version": 1,
        "task": "tarefa",
        "verify": {"commands": ["true"]},
        "limits": {"max_rounds": 2, "timeout_seconds": 10, "budget_usd": 1.0},
        "review": {
            "enabled": True,
            "reviewers": ["correctness", "security", "simplicity", "edge_cases"],
            "timeout_seconds": 10,
            "adapter": f'{sys.executable} "{ADAPTER}" {{reviewer}}',
            **review,
        },
        "run_dir": str(tmp_path / "runs"),
    }
    p = tmp_path / "gauntlet.yaml"
    p.write_text(json.dumps(cfg), encoding="utf-8")
    return p


def test_config_review_defaults_are_mvp1_compatible(tmp_path):
    p = tmp_path / "g.yaml"
    p.write_text(
        json.dumps(
            {
                "version": 1,
                "task": "t",
                "verify": {"commands": ["true"]},
                "limits": {"max_rounds": 1, "timeout_seconds": 5, "budget_usd": 1},
            }
        ),
        encoding="utf-8",
    )
    cfg = load(p)
    assert cfg.review["enabled"] is False
    assert "-m gauntlet.reviewers" in cfg.review["adapter"]


@pytest.mark.parametrize(
    "bad",
    [
        {"enabled": "yes"},
        {"reviewers": []},
        {"reviewers": ["correctness", "correctness"]},
        {"reviewers": ["unknown"]},
        {"timeout_seconds": 0},
        {"adapter": "  "},
    ],
)
def test_config_review_fail_closed(tmp_path, bad):
    p = _base_config(tmp_path, **bad)
    with pytest.raises(ConfigError):
        load(p)


def test_store_write_review_redacts(tmp_path):
    store = RunStore(tmp_path, "r1")
    secret = "sk-" + "abcdefgh1234"
    store.write_review("correctness", {"reviewer": "correctness", "summary": secret})
    raw = (store.path / "reviews" / "correctness.json").read_text()
    assert secret not in raw


def test_loop_review_block_escalates(tmp_path, monkeypatch):
    monkeypatch.setenv("GAUNTLET_TEST_VERDICT", "BLOCK")
    p = _base_config(tmp_path)
    cfg = load(p)
    store = RunStore(cfg.run_dir, "run-block")
    code, decision = execute(cfg, store)
    assert code == 1
    assert decision["outcome"] == "ESCALATE"
    assert decision["reason_code"] == "CRITICAL_FINDING"
    assert decision["review"]["blocked_by"]
    assert (store.path / "reviews" / "security.json").exists()


def test_loop_review_concern_keeps_pass(tmp_path, monkeypatch):
    monkeypatch.setenv("GAUNTLET_TEST_VERDICT", "CONCERN")
    p = _base_config(tmp_path)
    cfg = load(p)
    store = RunStore(cfg.run_dir, "run-concern")
    code, decision = execute(cfg, store)
    assert code == 0
    assert decision["outcome"] == "PASS"
    assert decision["review"]["concerns"] >= 1


def test_loop_preserves_review_history_per_round(tmp_path, monkeypatch):
    monkeypatch.setenv("GAUNTLET_TEST_VERDICT", "CONCERN")
    p = _base_config(tmp_path)
    # failing check forces FIX then MAX_ROUNDS -> 2 rounds, reviews each round
    cfg_text = json.loads(p.read_text(encoding="utf-8"))
    cfg_text["verify"]["commands"] = ["false"]
    cfg_text["limits"]["max_rounds"] = 2
    p.write_text(json.dumps(cfg_text), encoding="utf-8")
    cfg = load(p)
    store = RunStore(cfg.run_dir, "run-history")
    code, decision = execute(cfg, store)
    assert code == 1
    assert decision["outcome"] == "STOP"
    assert decision["reason_code"] == "MAX_ROUNDS"

    # history preserved
    assert (store.path / "reviews" / "round-1" / "security.json").exists()
    assert (store.path / "reviews" / "round-2" / "security.json").exists()
    assert (store.path / "rounds" / "round-1" / "changes.patch").exists()
    assert (store.path / "rounds" / "round-2" / "changes.patch").exists()
    # latest compat still present
    assert (store.path / "reviews" / "security.json").exists()
    assert (store.path / "changes.patch").exists()

    from gauntlet.store import read_rounds

    rounds = read_rounds(store.path)
    assert [r["round"] for r in rounds] == [1, 2]
    assert all("security" in r["reviews"] for r in rounds)
    assert all(
        r["decision"]["reason_code"] == "MAX_ROUNDS"
        or r["decision"]["reason_code"] == "CHECKS_FAILED"
        or r["decision"]["outcome"] in {"FIX", "STOP"}
        for r in rounds
    )
