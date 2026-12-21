"""E1-T02: JEV-as-a-Judge -> System-2 cascade and blind compare mode."""

from __future__ import annotations

import json
import os
import random
import subprocess
import threading
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path
from typing import Any

import pytest
import yaml

from hkit_data import judge
from hkit_data import judge_cascade as jc
from hkit_data.judge import ConfigError

OK_RECEIPT = {
    "decision": "allow",
    "exit_code": 0,
    "rule_id": "HG-STOP-OK",
    "reason": "fresh content-bound PASS receipt verified",
    "remediation": None,
}
DENY_RECEIPT = {
    "decision": "deny",
    "exit_code": 2,
    "rule_id": "HG-STOP-UNSATISFIED",
    "reason": "unsatisfied gate",
    "remediation": "Run hkit verify --diff",
}


class Spy:
    """Injectable fake that records calls and returns (or raises) a fixed result."""

    def __init__(self, result: Any) -> None:
        self.result = result
        self.calls: list[tuple[tuple[Any, ...], dict[str, Any]]] = []

    def __call__(self, *args: Any, **kwargs: Any) -> Any:
        self.calls.append((args, kwargs))
        if isinstance(self.result, BaseException):
            raise self.result
        return self.result


def _git(repo: Path, *args: str) -> str:
    return subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, text=True, check=True
    ).stdout.strip()


def _make_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "test@example.test")
    _git(repo, "config", "user.name", "Test")
    return repo


def _write_baseline(repo: Path) -> None:
    dest = repo / ".storage" / "slop-baseline.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(
        json.dumps({"max_file_lines": 738, "suppression_count": 0, "claude_md_lines": 31}),
        encoding="utf-8",
    )


def _commit(repo: Path, message: str) -> None:
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", message, "--allow-empty")


def _cfg(jev: dict[str, Any] | None = None, system2: dict[str, Any] | None = None) -> dict:
    cfg: dict[str, Any] = {
        "version": 1,
        "enabled": True,
        "scorecard": {"enabled": True, "pass_threshold": 75},
    }
    if jev is not None:
        cfg["jev"] = jev
    if system2 is not None:
        cfg["system2"] = system2
    return cfg


def _jev(**kw: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "enabled": True,
        "endpoint": "http://127.0.0.1:1/jev",
        "model": "jev",
        "questions": [{"id": "q1", "kind": "noul"}],
        "timeout_ms": 200,
    }
    base.update(kw)
    return base


def _s2(**kw: Any) -> dict[str, Any]:
    base: dict[str, Any] = {
        "enabled": True,
        "pool": "arch_reviewer",
        "trigger": "escalated_only",
        "enforcement": "advisory",
    }
    base.update(kw)
    return base


def _verdict(verdict: str = "PASS", gate: str = "G2") -> dict[str, Any]:
    return {
        "schema_version": "validation_verdict/1",
        "task_id": "pr",
        "gate": gate,
        "validator_model": "reviewer-model",
        "verdict": verdict,
        "findings": [],
        "scope_ok": True,
        "slop_budget_ok": True,
        "evidence_refs": ["pr-scorecard"],
    }


def _repo_with_config(tmp_path: Path, cfg: dict[str, Any]) -> Path:
    repo = _make_repo(tmp_path)
    dest = repo / ".hkit" / "judge.yaml"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(yaml.safe_dump(cfg), encoding="utf-8")
    _write_baseline(repo)
    _commit(repo, "base")
    return repo


def _ok(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)


# --- 1. P0 FAIL short-circuits every AI side effect ------------------------
def test_p0_fail_short_circuits_ai(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2(trigger="always")))
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: DENY_RECEIPT)
    post, runner, route = Spy({}), Spy(_verdict()), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert not post.calls and not runner.calls and not route.calls
    assert sc["verdict"] == "FAIL"
    assert sc["judge_path"] == "deterministic_only"
    assert len(sc["pillars"]) == 2


# --- 2. JEV confident -> semantic pillar, no System-2 ---------------------
# SPEC-H66:AC-3 — JEV vs System-2 cascade calibration and agreement logging.
def test_jev_high_confidence_is_semantic_pillar(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev()))
    _ok(monkeypatch)
    post, runner = Spy({"answers": [{"confidence": 0.97}]}), Spy(_verdict())
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner)
    assert post.calls and not runner.calls
    assert sc["judge_path"] == "jev_confident"
    assert len(sc["pillars"]) == 3
    assert sc["pillars"][2]["id"] == "semantic_scope_and_review"
    assert sc["pillars"][2]["weight"] == 0.20
    assert round(sum(p["weight"] for p in sc["pillars"]), 2) == 1.0
    assert sc["evidence_coverage"] == 1.0
    assert sc["validation_verdict"] is None
    assert sc["jev_summary"]["judge_path"] == "jev_confident"


# --- 3. low confidence escalates to System-2 ------------------------------
def test_jev_low_confidence_escalates_to_system2(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2()))
    _ok(monkeypatch)
    post = Spy({"answers": [{"confidence": 0.30}]})
    runner, route = Spy(_verdict("NEEDS_CHANGES", "G1")), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert post.calls and runner.calls and route.calls
    assert sc["judge_path"] == "escalated_system2"
    assert sc["validation_verdict"]["verdict"] == "NEEDS_CHANGES"
    assert sc["pillars"][2]["status"] == "WARN"
    assert "G1" in sc["pillars"][2]["notes"]


# SPEC-H64:AC-2 — JEV/System-2 may raise but never lower the deterministic risk floor.
# --- 4. risk path touched escalates even when JEV is confident ------------
def test_risk_path_escalation(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2()))
    _ok(monkeypatch)
    (repo / "schemas").mkdir()
    (repo / "schemas" / "new.json").write_text("{}", encoding="utf-8")
    post = Spy({"answers": [{"confidence": 0.99}]})
    runner, route = Spy(_verdict()), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert sc["jev_summary"]["risk_hit"] is True
    assert sc["jev_summary"]["escalate"] is True
    assert sc["judge_path"] == "escalated_system2"


# --- 5. many changed files escalate ---------------------------------------
def test_diff_files_escalate(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2(diff_files_escalate_gt=1)))
    _ok(monkeypatch)
    for i in range(2):
        (repo / f"note{i}.txt").write_text("x", encoding="utf-8")
    post = Spy({"answers": [{"confidence": 0.99}]})
    runner, route = Spy(_verdict()), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert sc["jev_summary"]["escalate"] is True
    assert "changed files" in sc["jev_summary"]["reason"]


# --- 6. offline skip vs escalate ------------------------------------------
# SPEC-H66:AC-3 — offline fail-closed, distinct-family reviewer and risk raise-only.
def test_offline_skip_omits_semantic_pillar(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _repo_with_config(
        tmp_path, _cfg(jev=_jev(on_offline="skip"), system2=_s2(trigger="always"))
    )
    _ok(monkeypatch)
    post, runner, route = Spy(OSError("offline")), Spy(_verdict()), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert post.calls and not runner.calls and not route.calls
    assert sc["jev_summary"]["offline"] is True
    assert sc["judge_path"] == "skipped_offline"
    assert len(sc["pillars"]) == 2
    assert sc["evidence_coverage"] == 1.0


def test_offline_escalate_runs_system2(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2()))
    _ok(monkeypatch)
    post, runner, route = Spy(OSError("offline")), Spy(_verdict()), Spy('{"primary":"rev"}')
    sc = judge.run_pr(repo, None, None, jev_post=post, system2_runner=runner, route_runner=route)
    assert post.calls and runner.calls
    assert sc["judge_path"] == "escalated_system2"


# --- 7. route reviewer family exclusion -----------------------------------
def test_select_reviewer_exclude_family(tmp_path: Path) -> None:
    route = Spy('{"primary":"reviewer-x"}')
    assert jc.select_reviewer(tmp_path, "arch_reviewer", None, runner=route) == "reviewer-x"
    assert "--exclude-family" not in route.calls[0][0][0]
    route2 = Spy('{"primary":"reviewer-x"}')
    jc.select_reviewer(tmp_path, "arch_reviewer", "claude", runner=route2)
    args = route2.calls[0][0][0]
    assert args[args.index("--exclude-family") + 1] == "claude"
    route3 = Spy('{"primary":"reviewer-x"}')
    jc.select_reviewer(tmp_path, "arch_reviewer", "", runner=route3)
    assert "--exclude-family" not in route3.calls[0][0][0]


# --- 8. CLI pr threads --implementer-family ------------------------------
def test_cli_pr_implementer_family(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2(trigger="always")))
    _ok(monkeypatch)
    post = Spy({"answers": [{"confidence": 0.90}]})
    runner, route = Spy(_verdict()), Spy('{"primary":"rev"}')
    code = judge.main(
        ["pr", "--repo", str(repo), "--implementer-family", "claude"],
        jev_post=post,
        system2_runner=runner,
        route_runner=route,
    )
    assert code == 0
    assert json.loads(capsys.readouterr().out)["judge_path"] == "escalated_system2"
    args = route.calls[0][0][0]
    assert args[args.index("--exclude-family") + 1] == "claude"


# --- 9. blind compare end-to-end -----------------------------------------
def test_cli_compare_end_to_end(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev()))
    labels = jc._anonymized("t-1", "seed-x")
    post = Spy({"choice": labels["candidate_b"], "confidence": 0.93})
    code = judge.main(
        [
            "compare",
            "--repo",
            str(repo),
            "--task-id",
            "t-1",
            "--candidate-a",
            "AAA",
            "--candidate-b",
            "BBB",
            "--seed",
            "seed-x",
        ],
        jev_post=post,
    )
    result = json.loads(capsys.readouterr().out)
    assert code == 0
    assert result["winner"] == "candidate_b"
    assert result["judge_path"] == "jev_confident"
    assert result["labels"] == labels


def test_compare_escalates_to_system2_on_low_confidence(tmp_path: Path) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev(), system2=_s2()))
    labels = jc._anonymized("t", "s")
    post = Spy({"choice": labels["candidate_a"], "confidence": 0.20})
    runner = Spy({"choice": labels["candidate_b"], "confidence": 0.80})
    route = Spy('{"primary":"rev"}')
    code, result = judge.run_compare(
        repo,
        task_id="t",
        candidate_a="AAA",
        candidate_b="BBB",
        seed="s",
        jev_post=post,
        system2_runner=runner,
        route_runner=route,
    )
    assert code == 0 and runner.calls
    assert result["judge_path"] == "escalated_system2"
    assert result["winner"] == "candidate_b"


def test_compare_with_both_gates_off_returns_three(tmp_path: Path) -> None:
    repo = _repo_with_config(tmp_path, _cfg())
    assert (
        judge.main(["compare", "--repo", str(repo), "--candidate-a", "A", "--candidate-b", "B"])
        == 3
    )


# --- 10. real POST against a local HTTP server ---------------------------
def test_local_http_server_post(tmp_path: Path) -> None:
    class Handler(BaseHTTPRequestHandler):
        def do_POST(self) -> None:
            length = int(self.headers.get("Content-Length", "0"))
            self.rfile.read(length)
            body = json.dumps({"answers": [{"confidence": 0.91}]}).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def log_message(self, *_args: Any) -> None:
            pass

    server = HTTPServer(("127.0.0.1", 0), Handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        port = server.server_address[1]
        cfg = _cfg(jev=_jev(endpoint=f"http://127.0.0.1:{port}/jev", timeout_ms=2000))
        repo = _repo_with_config(tmp_path, cfg)
        res = jc.run_jev_pr(repo, cfg, brief="b", receipt_summary="r")
        assert res["executed"] and res["judge_path"] == "jev_confident"
        assert res["min_confidence"] == 0.91
    finally:
        server.shutdown()
        server.server_close()
        thread.join(timeout=2)


# --- 11. api key env + loopback boundary ----------------------------------
def test_api_key_env_headers(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("HKIT_TEST_JEV_KEY", "secret-xyz")
    jev = {"api_key_env": "HKIT_TEST_JEV_KEY"}
    assert jc._headers(jev, "https://remote.example/jev")["Authorization"] == "Bearer secret-xyz"
    assert "Authorization" not in jc._headers(jev, "http://127.0.0.1:1234/jev")
    assert "Authorization" not in jc._headers({"enabled": True}, "https://remote.example/jev")


# --- 12. schema refinement -------------------------------------------------
def test_config_schema_accepts_object_questions_and_empty_endpoint() -> None:
    cfg = _cfg(
        jev={"enabled": True, "endpoint": "", "questions": [{"id": "q", "kind": "noul"}, "plain"]}
    )
    assert judge.validate_config(cfg) == cfg
    bad = _cfg(jev={"enabled": True, "questions": [{"id": "q", "kind": "bogus"}]})
    with pytest.raises(ConfigError):
        judge.validate_config(bad)


# --- 13. helper functions --------------------------------------------------
def test_helpers(tmp_path: Path) -> None:
    cfg = _cfg(system2=_s2(risk_paths=["custom/**"]))
    paths = jc.merged_risk_paths(cfg)
    assert "crates/hkit-core/**" in paths and "custom/**" in paths
    assert jc.risk_hit(["custom/x.rs"], paths)
    assert not jc.risk_hit(["README.md"], paths)
    repo = _repo_with_config(tmp_path, cfg)
    assert jc.changed_files(repo) == []
    (repo / "custom").mkdir()
    (repo / "custom" / "x").write_text("", encoding="utf-8")
    assert jc.changed_files(repo) == ["custom/x"]


def test_verdict_normalization_fail_closed() -> None:
    bad = _verdict()
    bad["verdict"] = "MAYBE"  # outside the canonical enum
    assert jc.normalize_verdict(bad, "m", "pr") is None
    assert jc.normalize_verdict(None, "m", "pr") is None
    malformed = _verdict()
    malformed["findings"] = [{"code": 123}]  # violates the findings schema
    assert jc.normalize_verdict(malformed, "m", "pr") is None
    ok = jc.normalize_verdict(_verdict("FAIL", "G0"), "m", "pr")
    assert ok["gate"] == "G0" and ok["verdict"] == "FAIL"
    assert jc.verdict_score(ok) == (0.0, "FAIL")


# SPEC-H25:AC-7 — every hkit opencode CLI call passes --standalone first.
def test_default_system2_runner_passes_standalone_first(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    bindir = tmp_path / "bin"
    bindir.mkdir()
    log = tmp_path / "argv.json"
    fake = bindir / "opencode"
    fake.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        "log = os.environ.get('FAKE_JUDGE_ARGV_LOG')\n"
        "if log:\n"
        "    open(log, 'w').write(json.dumps(sys.argv[1:]))\n"
        "print('{}')\n",
        encoding="utf-8",
    )
    fake.chmod(0o755)
    monkeypatch.setenv("FAKE_JUDGE_ARGV_LOG", str(log))
    monkeypatch.setenv("PATH", f"{bindir}:{os.environ['PATH']}")
    jc.default_system2_runner("prompt", "rev", tmp_path)
    argv = json.loads(log.read_text())
    assert argv[0] == "--standalone" and argv[1] == "run"


# --- 14. SPEC-H65:AC-1/AC-2 JEV risk fields, raise-only -------------------
# SPEC-H65:AC-2 — JEV triage reuses the cascade and resolves risk class/reasons.
def test_jev_risk_reads_highest_class_and_reasons() -> None:
    body = {"answers": [{"risk_class": "medium", "risk_reasons": ["scope drift"]}]}
    assert jc.jev_risk(body) == ("medium", ["scope drift"])
    assert jc.jev_risk({"risk_class": "bogus", "risk_reasons": ["x"]}) == (None, [])


@pytest.mark.parametrize(
    ("floor_class", "raised", "expected", "disagreement", "source"),
    [
        ("low", "high", "high", False, "jev"),
        ("low", None, "low", False, "floor"),
        ("critical", "low", "critical", True, "floor"),
        ("medium", "medium", "medium", False, "jev"),
        ("high", "bogus", "high", False, "floor"),
    ],
)
def test_risk_raise_only_decision_table(
    floor_class: str, raised: str | None, expected: str, disagreement: bool, source: str
) -> None:
    floor = {"class": floor_class, "policy_version": "risk_floor/1"}
    result = jc.risk_result(floor, raised, ["reason"])
    assert result["risk_class"] == expected and result["risk_floor"] == floor_class
    assert result["risk_disagreement"] is disagreement
    assert result["risk_source"] == source


def test_risk_floor_is_never_lowered_by_jev() -> None:
    rng = random.Random(20261216)
    for _ in range(200):
        floor_class = rng.choice(jc.RISK_CLASSES)
        raised = rng.choice((*jc.RISK_CLASSES, None, "bogus"))
        result = jc.risk_result({"class": floor_class, "policy_version": "v"}, raised, [])
        assert jc.RISK_RANK[result["risk_class"]] >= jc.RISK_RANK[floor_class]
        if raised in jc.RISK_CLASSES:
            assert result["risk_class"] == max(floor_class, raised, key=jc.RISK_RANK.__getitem__)
            assert result["risk_disagreement"] is (jc.RISK_RANK[raised] < jc.RISK_RANK[floor_class])


@pytest.mark.parametrize("stdout", ["", "not json", "{}", '{"class": "weird"}'])
def test_unknown_floor_fails_closed_to_high(stdout: str) -> None:
    assert jc.parse_floor(stdout)["class"] == "high"


def test_risk_floor_fails_closed_when_the_cli_raises(tmp_path: Path) -> None:
    def boom(_args: list[str]) -> str:
        raise OSError("hkit missing")

    assert jc.risk_floor(tmp_path, runner=boom) == {
        "class": "high",
        "policy_version": "unknown",
    }


def test_jev_offline_keeps_the_floor(tmp_path: Path) -> None:
    cfg = _cfg(jev=_jev(on_offline="skip"))
    repo = _repo_with_config(tmp_path, cfg)
    floor = {"class": "medium", "policy_version": "risk_floor/1"}
    result = jc.run_jev_pr(repo, cfg, post=Spy(OSError("offline")), floor=floor)
    assert result["offline"] is True and result["risk_class"] == "medium"
    assert result["risk_source"] == "floor" and result["risk_disagreement"] is False


def test_scorecard_records_risk_fields(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo_with_config(tmp_path, _cfg(jev=_jev()))
    _ok(monkeypatch)
    monkeypatch.setattr(
        jc, "risk_floor", lambda *_a, **_k: {"class": "low", "policy_version": "risk_floor/1"}
    )
    post = Spy({"answers": [{"confidence": 0.97}], "risk_class": "high", "risk_reasons": ["auth"]})
    scorecard = judge.run_pr(repo, None, None, jev_post=post)
    assert scorecard["risk_class"] == "high" and scorecard["risk_floor"] == "low"
    assert scorecard["risk_source"] == "jev" and scorecard["risk_reasons"] == ["auth"]
    assert scorecard["risk_policy_version"] == "risk_floor/1"
