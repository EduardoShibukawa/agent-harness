"""E4-T02: periodic calibration (daily-mine / weekly-calibrate / landing), fully offline."""

from __future__ import annotations

import json
import subprocess
import sys
from dataclasses import replace
from pathlib import Path
from typing import Any

import pytest
import yaml
from jsonschema import Draft202012Validator

from hkit_data import calibrate, recursion
from hkit_data.calibrate import ConfigError
from hkit_data.verify_common import load_schema

R = subprocess.run
BASE = {
    "version": 1,
    "enabled": True,
    "mode": "parallel",
    "k": 1,
    "editable_surface": ["templates"],
    "probe_timeout_sec": 60,
    "max_cases_per_cycle": 2,
    "max_tokens_per_cycle": 100000,
    "max_usd_per_cycle": 5.0,
}
CONFIG_REL = Path(".hkit") / "harness2.yaml"


def _cfg(**up: Any) -> dict[str, Any]:
    return {**BASE, **up}


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _repo(tmp: Path, config: dict[str, Any] | None = None, **up: Any) -> Path:
    repo = tmp / "repo"
    _write(repo / CONFIG_REL, yaml.safe_dump(config if config is not None else _cfg(**up)))
    return repo


def _git(repo: Path, *args: str) -> subprocess.CompletedProcess[str]:
    return R(["git", "-C", str(repo), *args], capture_output=True, text=True, check=True)


def _init(repo: Path) -> None:
    _write(repo / ".gitignore", ".storage/\n")
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "t@e.com")
    _git(repo, "config", "user.name", "T")
    _git(repo, "add", ".")
    _git(repo, "commit", "-qm", "base")


def _queue(repo: Path, cases: list[dict[str, Any]]) -> None:
    _write(repo / calibrate.QUEUE_REL, json.dumps({"cases": cases}))


def _case(cid: str = "c1") -> dict[str, Any]:
    return {"case_id": cid, "input": "x", "pain_score": 1.0, "source": "judge"}


def _judge(repo: Path, name: str, **payload: Any) -> None:
    _write(repo / calibrate.JUDGE_REL / f"{name}.json", json.dumps(payload))


def _outcome(**up: Any) -> dict[str, Any]:
    return {"decision": "COMPOSE", "cases": [{"decision": "COMPOSE"}], **up}


def _no_landing(*a: Any, **k: Any) -> dict[str, Any]:
    return {"status": "disabled"}


def _rich(cue: str) -> dict[str, Any]:
    return {"case_id": "c1", "cue": cue, "lesson": "L"}


def test_disabled_and_invalid(tmp_path: Path) -> None:
    missing = tmp_path / "missing"
    missing.mkdir()
    assert calibrate.load_calibration_config(missing) is None
    for result in (calibrate.daily_mine(missing), calibrate.weekly_calibrate(missing)):
        assert result["status"] == "disabled" and result["spent_usd"] == 0.0
    assert not (missing / ".storage").exists()
    off = _repo(tmp_path / "off", enabled=False, schedule={"daily_mine": True})
    assert calibrate.load_calibration_config(off) is None
    assert calibrate.daily_mine(off)["status"] == "disabled"
    bad_yaml = _repo(tmp_path / "yaml")
    _write(bad_yaml / CONFIG_REL, "version: [1,\n")
    with pytest.raises(ConfigError):
        calibrate.load_calibration_config(bad_yaml)
    assert calibrate.main(["daily-mine", "--repo", str(bad_yaml)]) == 2
    bad_schema = _repo(tmp_path / "schema", k=0)
    with pytest.raises(ConfigError):
        calibrate.load_calibration_config(bad_schema)
    assert calibrate.main(["weekly-calibrate", "--repo", str(bad_schema)]) == 2


def test_schema_boolean_and_nested_forms() -> None:
    v = Draft202012Validator(load_schema("harness2_config.schema.json"))
    ok = [
        {"version": 1, "library": {"scope": ["by_project"]}, "schedule": {"daily_mine": True}},
        {"version": 1, "schedule": {"daily_mine": {"enabled": True, "top_n_pain": 3}}},
        {"version": 1, "schedule": {"weekly_calibrate": {"enabled": True, "cadence_days": 7}}},
    ]
    bad = [
        {"version": 1, "library": {"scope": "global"}},
        {"version": 1, "schedule": {"daily_mine": {"enabled": True, "top_n_pain": 0}}},
        {"version": 1, "schedule": {"weekly_calibrate": {"enabled": True, "bogus": 1}}},
    ]
    assert all(v.is_valid(x) for x in ok) and not any(v.is_valid(x) for x in bad)


# SPEC-H66:AC-3 — calibration set: mine, redact and label offline with provenance.
def test_daily_mine_offline_redacts_and_writes_queue(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _repo(tmp_path, schedule={"daily_mine": {"enabled": True, "top_n_pain": 2}})
    _init(repo)
    _judge(
        repo, "good", verdict="key sk-abcdefghijklmnop leaked", effective_score=55, git_sha="abc"
    )
    _write(repo / calibrate.JUDGE_REL / "bad.json", "{not json")
    head, branches = _git(repo, "rev-parse", "HEAD").stdout, _git(repo, "branch", "--list").stdout

    def block(*a: Any, **k: Any) -> None:
        raise AssertionError("daily_mine must not spawn subprocesses")

    with monkeypatch.context() as patch:
        patch.setattr(calibrate.subprocess, "run", block)
        result = calibrate.daily_mine(repo, date="20260101")
    assert result["status"] == "completed" and result["malformed_skipped"] == 1
    assert result["queued"] == 1
    raw = (repo / calibrate.QUEUE_REL).read_text(encoding="utf-8")
    data = json.loads(raw)
    assert data["generated_on"] == "20260101" and data["cases"][0]["pain_score"] == 45.0
    assert "[REDACTED_API_KEY]" in raw and "sk-abcdefghijklmnop" not in raw
    assert not list((repo / calibrate.QUEUE_REL).parent.glob("*.tmp-*"))
    assert _git(repo, "rev-parse", "HEAD").stdout == head
    assert _git(repo, "branch", "--list").stdout == branches


def test_daily_mine_blocks_protected_paths(tmp_path: Path) -> None:
    repo = _repo(tmp_path, schedule={"daily_mine": True})
    _judge(repo, "leak", verdict="see opencode.db for details", effective_score=10)
    with pytest.raises(ConfigError, match="protected path"):
        calibrate.daily_mine(repo, date="20260101")


def test_weekly_empty_queue_and_judge_argv(tmp_path: Path) -> None:
    repo = _repo(tmp_path, schedule={"weekly_calibrate": {"enabled": True, "cadence_days": 7}})
    cfg = calibrate.load_calibration_config(repo)
    seen: list[list[str]] = []

    def spy(argv: Any, **kwargs: Any) -> subprocess.CompletedProcess[str]:
        seen.append(list(argv))
        return subprocess.CompletedProcess(argv, 0, "", "")

    empty = calibrate.weekly_calibrate(repo, config=cfg, run_fn=spy)
    assert empty["decision"] == "KEEP_BASE" and empty["mutations"] == 0 and seen == []
    _queue(repo, [_case()])
    result = calibrate.weekly_calibrate(
        repo, config=cfg, cycle_fn=_outcome, run_fn=spy, apply_landing_fn=_no_landing
    )
    assert result["decision"] == "COMPOSE"
    assert seen[0] == [*calibrate.JUDGE_ARGV, str(repo)] and "hkit judge" not in " ".join(seen[0])


def test_landing_report_only_redacts_and_stays_clean(tmp_path: Path) -> None:
    repo = _repo(tmp_path, landing={"mode": "report_only"}, schedule={"weekly_calibrate": True})
    _init(repo)
    evidence = {**_rich("sk-aaaaaaaaaa"), "harness_diff": "+sk-bbbbbbbbbb\n"}
    result = calibrate.apply_landing(repo, evidence, date="20260101")
    assert result["status"] == "completed" and result["mode"] == "report_only"
    text = Path(result["report"]).read_text(encoding="utf-8")
    assert "[REDACTED_API_KEY]" in text and "sk-aaaaaaaaaa" not in text
    assert ".storage/" not in text
    assert _git(repo, "status", "--porcelain").stdout == ""


def test_landing_staging_branch_is_disposable(tmp_path: Path) -> None:
    repo = _repo(tmp_path, landing={"mode": "staging_branch"}, schedule={"weekly_calibrate": True})
    _init(repo)
    head = _git(repo, "rev-parse", "HEAD").stdout
    branches: list[str] = []

    def verify(wt: Path, **kwargs: Any) -> dict[str, Any]:
        branches.append(_git(wt, "rev-parse", "--abbrev-ref", "HEAD").stdout.strip())
        return {"status": "pass"}

    result = calibrate.apply_landing(repo, _rich("L"), date="20260101", verify_fn=verify)
    assert result["branch"] == "chore/harness-weekly-20260101"
    assert branches == ["chore/harness-weekly-20260101"]
    assert not (repo / calibrate.STAGING_REL / "weekly-20260101").exists()
    assert _git(repo, "rev-parse", "HEAD").stdout == head
    assert _git(repo, "status", "--porcelain").stdout == ""
    assert _git(repo, "branch", "--list", result["branch"]).stdout == ""


def test_landing_draft_pr_caps_pr_and_ignores_auto_approve(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("HKIT_AUTO_APPROVE", "1")
    monkeypatch.setenv("HIKIT_AUTO_APPROVE", "1")
    assert calibrate.auto_approve_ignored() == ["HKIT_AUTO_APPROVE", "HIKIT_AUTO_APPROVE"]
    repo = _repo(tmp_path, landing={"mode": "draft_pr"}, schedule={"weekly_calibrate": True})
    _init(repo)
    pr_calls: list[str] = []
    commands: list[str] = []

    def push(br: str, **k: Any) -> dict[str, Any]:
        commands.append("push")
        return {"status": "ok"}

    def pr(br: str, **k: Any) -> dict[str, Any]:
        pr_calls.append(br)
        commands.append("pr")
        return {"status": "draft", "url": "https://example.invalid/pr/1"}

    evidence = {**_rich("sk-cccccccccc"), "harness_diff": "+sk-dddddddddd\n"}
    result = calibrate.apply_landing(
        repo,
        evidence,
        date="20260101",
        verify_fn=lambda wt, **k: {"status": "pass"},
        push_fn=push,
        pr_fn=pr,
    )
    assert result["draft_pr_count"] == 1 and pr_calls == ["chore/harness-weekly-20260101"]
    assert result["auto_approve_ignored"] == ["HKIT_AUTO_APPROVE", "HIKIT_AUTO_APPROVE"]
    assert result["auto_merge"] is False
    assert not any(c in commands for c in ("merge", "approve"))
    text = Path(result["report"]).read_text(encoding="utf-8")
    assert "[REDACTED_API_KEY]" in text and "sk-cccccccccc" not in text
    assert ".storage/" not in text


# SPEC-H36:AC-1 — add_entry is gated by the schema flag and carries provenance.
def test_weekly_cycle_kwargs_and_add_entry(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _repo(
        tmp_path,
        schedule={"weekly_calibrate": {"enabled": True, "cadence_days": 7}},
        library={"enabled": True, "root": "lib", "scope": "by_project", "inject_in_propose": True},
    )
    cfg = calibrate.load_calibration_config(repo)
    assert cfg is not None and cfg.library_enabled and cfg.weekly_calibrate
    entries: list[tuple[str, dict[str, Any]]] = []

    class FakeLibrary:
        def __init__(self, repo: Any, *, root: Any = None) -> None:
            self.root = root

        def render_for_propose(self, limit: int = 5) -> str:
            return "EVIDENCE BOUNDARY"

        def add_entry(self, slug: str, **kw: Any) -> None:
            entries.append((slug, kw))

    monkeypatch.setattr(calibrate, "Library", FakeLibrary)
    seen: list[dict[str, Any]] = []

    def cycle(**kw: Any) -> dict[str, Any]:
        seen.append(kw)
        return _outcome(active_tokens=2, spent_usd=0.1)

    monkeypatch.setattr(calibrate.recursion, "run_cycle", cycle)
    _queue(repo, [_case()])
    result = calibrate.weekly_calibrate(
        repo, config=replace(cfg, library_add_entry=True), apply_landing_fn=_no_landing
    )
    assert result["decision"] == "COMPOSE" and len(seen) == 1
    assert "brief" not in seen[0] and seen[0]["dry_run"] is False
    assert seen[0]["cases"][0]["library_context"] == "EVIDENCE BOUNDARY"
    assert len(entries) == 1 and entries[0][1]["evidence"] == {
        "run_id": "weekly",
        "receipt_hash": "",
    }
    _queue(repo, [_case("c2")])
    entries.clear()
    calibrate.weekly_calibrate(
        repo,
        config=replace(cfg, library_add_entry=True),
        cycle_fn=lambda **k: _outcome(run_id="run-77", receipt_hash="rcpt-1"),
        apply_landing_fn=_no_landing,
    )
    assert entries[0][1]["evidence"] == {"run_id": "run-77", "receipt_hash": "rcpt-1"}


def test_decision_fallback_and_dry_run(tmp_path: Path) -> None:
    repo = _repo(tmp_path, schedule={"weekly_calibrate": True})
    cfg = calibrate.load_calibration_config(repo)
    _queue(repo, [_case()])

    def no_decision(**k: Any) -> dict[str, Any]:
        return {"status": "completed"}

    fallback = calibrate.weekly_calibrate(repo, config=cfg, cycle_fn=no_decision)
    assert fallback["decision"] == "KEEP_BASE" and fallback["mutations"] == 0
    _queue(repo, [_case("c2")])
    landed: list[Any] = []

    def landing(*a: Any, **k: Any) -> dict[str, Any]:
        landed.append(a)
        return {"status": "completed"}

    dry = calibrate.weekly_calibrate(
        repo, config=cfg, dry_run=True, cycle_fn=_outcome, apply_landing_fn=landing
    )
    assert dry["decision"] == "COMPOSE" and landed == []


def test_recursion_cli_forwards_calibration(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _repo(tmp_path)
    calls: list[list[str]] = []

    def fake(argv: Any = None) -> int:
        calls.append(list(argv or []))
        return 0

    monkeypatch.setattr(calibrate, "main", fake)
    assert recursion.main(["daily-mine", "--repo", str(repo)]) == 0
    assert recursion.main(["weekly-calibrate", "--repo", str(repo), "--dry-run"]) == 0
    assert calls == [
        ["daily-mine", "--repo", str(repo)],
        ["weekly-calibrate", "--repo", str(repo), "--dry-run"],
    ]
    monkeypatch.setattr(sys, "argv", ["hkit-recursion", "daily-mine", "--repo", str(repo)])
    assert recursion.main() == 0
    assert calls[-1] == ["daily-mine", "--repo", str(repo)]


PROJECT_SKILL = "---\ndescription: My skill\n---\nbody\n"
PROJECT_TREE = {".hkit/skills/my-skill/SKILL.md": PROJECT_SKILL}


# SPEC-H36:AC-1 — a tampered or missing receipt_hash is rejected and recorded.
def test_library_rejection_is_recorded(tmp_path: Path) -> None:
    root = str(tmp_path / "lib")
    repo = _repo(
        tmp_path,
        schedule={"weekly_calibrate": {"enabled": True, "cadence_days": 7}},
        library={"enabled": True, "root": root, "scope": "by_project", "add_entry": True},
    )
    cfg = calibrate.load_calibration_config(repo)
    assert cfg is not None and cfg.library_add_entry
    _queue(repo, [_case()])
    tampered = calibrate.weekly_calibrate(
        repo,
        config=cfg,
        cycle_fn=lambda **k: _outcome(run_id="run-1", receipt_hash="tampered"),
        apply_landing_fn=_no_landing,
    )
    assert "library_rejected" in tampered
    assert "receipt_hash not found" in tampered["library_rejected"]
    assert not (tmp_path / "lib").exists()  # never write an unverified entry
    _queue(repo, [_case("c2")])
    missing = calibrate.weekly_calibrate(
        repo, config=cfg, cycle_fn=lambda **k: _outcome(), apply_landing_fn=_no_landing
    )
    assert "receipt_hash must be a non-empty string" in missing["library_rejected"]


# SPEC-H36:AC-1 — receipt_hash, run_id and surface_tree reach apply_landing.
def test_weekly_calibrate_forwards_provenance_to_landing(tmp_path: Path) -> None:
    repo = _repo(tmp_path, schedule={"weekly_calibrate": True})
    cfg = calibrate.load_calibration_config(repo)
    seen: list[dict[str, Any]] = []

    def landing(_repo: Any, evidence: dict[str, Any], **k: Any) -> dict[str, Any]:
        seen.append(evidence)
        return {"status": "disabled"}

    _queue(repo, [_case()])
    calibrate.weekly_calibrate(
        repo,
        config=cfg,
        cycle_fn=lambda **k: _outcome(
            run_id="run-9", receipt_hash="rcpt-9", surface_tree=PROJECT_TREE
        ),
        apply_landing_fn=landing,
    )
    assert seen[0]["run_id"] == "run-9"
    assert seen[0]["receipt_hash"] == "rcpt-9"
    assert seen[0]["surface_tree"] == PROJECT_TREE
    _queue(repo, [_case("c2")])
    outcome = {
        "decision": "COMPOSE",
        "cases": [
            {
                "decision": "COMPOSE",
                "run_id": "run-10",
                "receipt_hash": "rcpt-10",
                "surface_tree": PROJECT_TREE,
            }
        ],
    }
    calibrate.weekly_calibrate(
        repo, config=cfg, cycle_fn=lambda **k: outcome, apply_landing_fn=landing
    )
    assert seen[1]["run_id"] == "run-10"
    assert seen[1]["receipt_hash"] == "rcpt-10"
    assert seen[1]["surface_tree"] == PROJECT_TREE


# SPEC-H36:AC-1 — apply_landing commits .hkit/skills/ and opens the draft PR.
def test_apply_landing_commits_surface_tree_and_gh_pr(tmp_path: Path) -> None:
    repo = _repo(tmp_path, landing={"mode": "draft_pr"}, schedule={"weekly_calibrate": True})
    _init(repo)
    head = _git(repo, "rev-parse", "HEAD").stdout
    commands: list[list[str]] = []

    def runner(argv: Any, **kw: Any) -> subprocess.CompletedProcess[str]:
        commands.append([str(a) for a in argv])
        if str(argv[0]) == "gh":
            return subprocess.CompletedProcess(argv, 0, "draft", "")
        return R(
            [str(a) for a in argv],
            cwd=kw.get("cwd"),
            capture_output=True,
            text=True,
            check=False,
        )

    seen: dict[str, Any] = {}

    def verify(wt: Path, **kw: Any) -> dict[str, Any]:
        seen["files"] = _git(wt, "show", "--pretty=format:", "--name-only", "HEAD").stdout.split()
        seen["branch"] = _git(wt, "rev-parse", "--abbrev-ref", "HEAD").stdout.strip()
        seen["content"] = (wt / ".hkit" / "skills" / "my-skill" / "SKILL.md").read_text()
        return {"status": "pass"}

    result = calibrate.apply_landing(
        repo,
        {**_rich("L"), "surface_tree": PROJECT_TREE},
        date="20260101",
        run_fn=runner,
        verify_fn=verify,
        push_fn=lambda br, **k: {"status": "ok"},
    )
    assert result["status"] == "completed" and result["draft_pr_count"] == 1
    assert seen["branch"] == "chore/harness-weekly-20260101"
    assert ".hkit/skills/my-skill/SKILL.md" in seen["files"]
    assert seen["content"] == PROJECT_SKILL
    assert any(cmd[:4] == ["gh", "pr", "create", "--draft"] for cmd in commands)
    assert not (repo / calibrate.STAGING_REL / "weekly-20260101").exists()
    assert _git(repo, "rev-parse", "HEAD").stdout == head
    assert _git(repo, "status", "--porcelain").stdout == ""


@pytest.mark.parametrize(
    "path",
    [
        "../evil.md",
        ".hkit/harness2.yaml",
        ".hkit/skills/review/SKILL.md",
        ".hkit/skills/hkit-x/SKILL.md",
    ],
)
def test_apply_landing_rejects_invalid_surface_tree(tmp_path: Path, path: str) -> None:
    repo = _repo(tmp_path, landing={"mode": "staging_branch"}, schedule={"weekly_calibrate": True})
    _init(repo)
    with pytest.raises(ConfigError):
        calibrate.apply_landing(
            repo,
            {**_rich("L"), "surface_tree": {path: "text\n"}},
            date="20260101",
            verify_fn=lambda wt, **k: {"status": "pass"},
        )
    assert _git(repo, "status", "--porcelain").stdout == ""
