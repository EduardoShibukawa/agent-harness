"""E1-T01: opt-in judge config, strict receipt gate, and $0 deterministic scorecard."""

from __future__ import annotations

import json
import subprocess
from pathlib import Path
from typing import Any

import pytest

from hkit_data import judge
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
ENABLED_CONFIG = (
    "version: 1\n"
    "enabled: true\n"
    "scorecard:\n"
    "  enabled: true\n"
    "  pass_threshold: 75\n"
    "system2:\n"
    "  enabled: false\n"
    "  enforcement: advisory\n"
)


def _git(repo: Path, *args: str) -> str:
    done = subprocess.run(
        ["git", "-C", str(repo), *args],
        capture_output=True,
        text=True,
        check=True,
    )
    return done.stdout.strip()


def _make_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "test@example.test")
    _git(repo, "config", "user.name", "Test")
    return repo


def _write_baseline(repo: Path, **overrides: Any) -> None:
    baseline = {
        "max_file_lines": 738,
        "suppression_count": 0,
        "crate_count": 2,
        "claude_md_lines": 31,
    }
    baseline.update(overrides)
    dest = repo / ".storage" / "slop-baseline.json"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(json.dumps(baseline), encoding="utf-8")


def _write_config(repo: Path, text: str) -> None:
    dest = repo / ".hkit" / "judge.yaml"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(text, encoding="utf-8")


def _commit(repo: Path, message: str) -> str:
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", message, "--allow-empty")
    return _git(repo, "rev-parse", "HEAD")


def _score(repo: Path, *, base: str | None = None) -> dict[str, Any]:
    return judge.run_pr(repo, base, None)


# --- 1. absent config -> disabled (exit 0, zero network) -------------------
def test_absent_config_disabled_and_no_network(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys
) -> None:
    repo = _make_repo(tmp_path)
    _commit(repo, "base")

    def no_network(*_args: Any, **_kwargs: Any) -> None:
        raise AssertionError("judge must not perform network I/O")

    monkeypatch.setattr("urllib.request.urlopen", no_network, raising=True)
    monkeypatch.setattr("socket.create_connection", no_network, raising=True)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: None)

    code = judge.main(["pr", "--repo", str(repo)])
    scorecard = json.loads(capsys.readouterr().out)
    assert code == 0
    assert scorecard["judge_path"] == "disabled"
    assert scorecard["jev_summary"] is None
    assert scorecard["validation_verdict"] is None


# --- 2. invalid YAML / schema -> exit 2 ------------------------------------
@pytest.mark.parametrize(
    "text",
    ["version: [unterminated\n", "version: 2\n", "version: 1\nunknown_key: 1\n"],
)
def test_invalid_config_exit_two(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys, text: str
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, text)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)
    code = judge.main(["pr", "--repo", str(repo)])
    assert code == 2
    assert "judge" in capsys.readouterr().err.lower()


def test_non_mapping_config_exit_two(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, "- version\n- 1\n")
    with pytest.raises(ConfigError, match="mapping"):
        judge.load_config(repo, None)


# --- 3. base-commit config prevents PR-head self-disabling -----------------
def test_base_config_prevents_head_self_disable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    base = _commit(repo, "base with enabling config")
    _write_baseline(repo)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)

    from_base = _score(repo, base=base)
    assert from_base["judge_path"] == "deterministic_only"
    assert from_base["base_sha"] == base

    # PR head disables the judge - must NOT affect the base-sourced decision.
    _write_config(repo, "version: 1\nenabled: false\n")
    from_head = _score(repo)
    assert from_head["judge_path"] == "disabled"
    assert _score(repo, base=base)["judge_path"] == "deterministic_only"


def test_missing_base_config_is_disabled(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _make_repo(tmp_path)
    base = _commit(repo, "base without config")
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)
    # base has no config -> disabled even though head has one
    assert _score(repo, base=base)["judge_path"] == "disabled"


# --- 4. strict receipt: DEVNULL + HG-STOP-OK; deny still FAILs P0 ----------
def _intercept_hook(monkeypatch: pytest.MonkeyPatch, receipt: dict[str, Any]) -> list[Any]:
    calls: list[Any] = []
    real_run = subprocess.run

    def fake_run(*args: Any, **kwargs: Any):
        if args and isinstance(args[0], list) and args[0][:2] == ["hkit", "hook"]:
            calls.append((args[0], kwargs))
            return subprocess.CompletedProcess(args[0], 0, stdout=json.dumps(receipt))
        return real_run(*args, **kwargs)

    monkeypatch.setattr(judge.subprocess, "run", fake_run)
    return calls


def test_receipt_unsatisfied_fails_p0_even_with_exit_zero(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo)
    calls = _intercept_hook(monkeypatch, DENY_RECEIPT)

    code = judge.main(["pr", "--repo", str(repo)])
    assert code == 0  # advisory enforcement: fail-closed score, not a CLI crash
    assert calls and calls[0][1]["stdin"] is subprocess.DEVNULL
    scorecard = judge.run_pr(repo, None, None)
    gates = {g["id"]: g for g in scorecard["hard_gates"]}
    assert gates["HG-STOP-OK"]["tier"] == "P0"
    assert gates["HG-STOP-OK"]["status"] == "FAIL"
    assert scorecard["receipt_rule_id"] == "HG-STOP-UNSATISFIED"
    assert scorecard["verdict"] == "FAIL"


def test_ok_receipt_uses_devnull_and_required_rule(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    calls = _intercept_hook(monkeypatch, OK_RECEIPT)
    judge.run_pr(repo, None, None)
    assert calls and calls[0][1]["stdin"] is subprocess.DEVNULL
    assert calls[0][0][:3] == ["hkit", "hook", "stop"]


# --- 5. $0 score_report reaches 100/A without OTLP -------------------------
def test_deterministic_score_reaches_100_grade_a(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)

    scorecard = _score(repo)
    assert scorecard["verdict"] == "PASS"
    assert scorecard["effective_score"] == 100
    assert scorecard["grade"] == "A"
    assert scorecard["evidence_coverage"] == 1.0
    assert scorecard["score_interval"] == [100.0, 100.0]
    assert [(p["id"], p["weight"]) for p in scorecard["pillars"]] == [
        ("verification_and_layers", 0.55),
        ("slop_and_budget_discipline", 0.45),
    ]
    assert sum(p["weight"] for p in scorecard["pillars"]) == 1.0


def test_budget_drift_lowers_deterministic_score(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo, max_file_lines=900, suppression_count=2)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)
    scorecard = _score(repo)
    assert scorecard["verdict"] == "WARN"
    assert scorecard["effective_score"] < 100
    assert scorecard["grade"] != "A"


# --- 6. scorecard schema validation ----------------------------------------
def test_scorecard_validates_against_schema(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)
    scorecard = _score(repo)
    judge._schema_validator(judge.SCORECARD_SCHEMA).validate(scorecard)
    judge.validate_scorecard(scorecard)

    bad = dict(scorecard, judge_path="bogus")
    with pytest.raises(ConfigError, match="judge_path"):
        judge.validate_scorecard(bad)
    missing = {k: v for k, v in scorecard.items() if k != "pillars"}
    with pytest.raises(ConfigError):
        judge.validate_scorecard(missing)


def test_custom_output_persists_scorecard(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _make_repo(tmp_path)
    _write_config(repo, ENABLED_CONFIG)
    _write_baseline(repo)
    monkeypatch.setattr(judge, "_stop_receipt", lambda _repo: OK_RECEIPT)
    out = tmp_path / "nested" / "scorecard.json"
    judge.run_pr(repo, None, out)
    assert json.loads(out.read_text(encoding="utf-8"))["schema_version"] == "pr_scorecard/1"


def test_compare_is_clean_stub(tmp_path: Path) -> None:
    assert judge.main(["compare", "--repo", str(tmp_path)]) == 3
