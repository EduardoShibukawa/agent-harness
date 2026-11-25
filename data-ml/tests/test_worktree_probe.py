"""E3-T01: disposable git-worktree Probe lifecycle, tamper lock, and config schema."""

from __future__ import annotations

import os
import subprocess
from pathlib import Path

import pytest
import yaml
from jsonschema import Draft202012Validator

from hkit_data import worktree_probe as wp
from hkit_data.worktree_probe import ConfigError

VALID_CONFIG = {
    "version": 1,
    "enabled": True,
    "mode": "parallel",
    "k": 3,
    "editable_surface": ["skills_agent_guidance", "routing_worker_patch"],
    "always_on_max": 4000,
    "max_skill_lines": 200,
    "max_cases_per_cycle": 3,
    "max_tokens_per_cycle": 150000,
    "max_usd_per_cycle": 3.5,
    "probe_timeout_sec": 120,
    "triggers": {"top_n_pain": 5, "min_pain_score": 0.6, "include_failed_dogfood": True},
    "library": {
        "enabled": True,
        "root": ".storage/harness/library",
        "scope": ["by_project"],
        "inject_in_propose": True,
    },
    "schedule": {"daily_mine": True, "weekly_calibrate": False},
    "landing": {"mode": "staging_branch"},
}
MIN_CONFIG = {"version": 1}


def _git(repo: Path, *args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        ["git", "-C", str(repo), *args], capture_output=True, text=True, check=check
    )


def _make_repo(tmp_path: Path) -> Path:
    repo = tmp_path / "repo"
    repo.mkdir()
    _git(repo, "init", "-q")
    _git(repo, "config", "user.email", "test@example.test")
    _git(repo, "config", "user.name", "Test")
    (repo / "README.md").write_text("seed\n")
    (repo / "harness.yaml").write_text(
        "version: 1\nproject_name: demo\nverify_rules: []\n"
        "post_checks: []\nslop_budget:\n  max_file_lines: 750\n"
        "protected_paths: [harness.yaml]\n"
    )
    (repo / "packs").mkdir()
    (repo / "packs" / "python.json").write_text('{"name":"python"}\n')
    (repo / "skills").mkdir()
    (repo / "skills" / "orchestrate").mkdir()
    (repo / "skills" / "orchestrate" / "SKILL.md").write_text("---\nname: orchestrate\n---\nold\n")
    _git(repo, "add", "-A")
    _git(repo, "commit", "-qm", "seed")
    return repo


def _fake_bin(tmp_path: Path) -> Path:
    """Fake `hkit` shell script that records env and simulates rollout effects."""
    bin_dir = tmp_path / "fakebin"
    bin_dir.mkdir()
    hkit = bin_dir / "hkit"
    hkit.write_text(
        "#!/bin/sh\n"
        'printf "%s\\n" "$HKIT_REPO|$HKIT_BREW_BIN_DIR|${HKIT_NO_WRAP-UNSET}"'
        ' > "$HKIT_REPO/.storage/harness/child_env.txt"\n'
        'mkdir -p "$HKIT_REPO/.storage/harness"\n'
        'printf "%s\\n" "$HKIT_REPO|$HKIT_BREW_BIN_DIR|${HKIT_NO_WRAP-UNSET}"'
        ' > "$HKIT_REPO/.storage/harness/child_env.txt"\n'
        'printf "event\\n" >> "$HKIT_REPO/.storage/harness/hook_events.jsonl"\n'
        'case "$1 $2" in\n'
        '  "install-user ") mkdir -p "$HOME/.config/opencode/skills/hkit-orchestrate"'
        ' "$HOME/.claude/skills/hkit-reflect"; printf "default\\n"'
        ' > "$HOME/.config/opencode/skills/hkit-orchestrate/SKILL.md";;'
        '  "run wrap") echo "child ran";;'
        "esac\n"
        "exit 0\n"
    )
    hkit.chmod(0o755)
    return bin_dir


def _base_env(bin_dir: Path) -> dict[str, str]:
    env = dict(os.environ)
    env["PATH"] = f"{bin_dir}:{env.get('PATH', '')}"
    for key in ("HKIT_NO_WRAP", "HKIT_REPO", "ORCA_AGENT_SESSION_ID", "HKIT_BREW_BIN_DIR"):
        env.pop(key, None)
    return env


def test_worktree_created_and_cleaned(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    repo = _make_repo(tmp_path)
    bin_dir = _fake_bin(tmp_path)
    monkeypatch.setenv("PATH", f"{bin_dir}:{os.environ.get('PATH', '')}")
    for key in ("HKIT_NO_WRAP", "HKIT_REPO", "HKIT_BREW_BIN_DIR"):
        monkeypatch.delenv(key, raising=False)
    token = wp._child_token("cycle-1", "a")
    before = _git(repo, "worktree", "list").stdout
    result = wp.run_probe(
        repo=repo,
        cycle_id="cycle-1",
        label="a",
        command=["echo", "child"],
        base_sha=wp._git_sha(repo),
    )
    assert not result.error, result.error
    assert token  # deterministic label token
    after = _git(repo, "worktree", "list").stdout
    assert len(after.splitlines()) == len(before.splitlines()), (before, after)
    wt_root = repo / ".storage" / "harness" / "worktrees" / "cycle-1"
    assert not (wt_root / "a").exists()


def test_child_env_sandbox_and_skill_override(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    bin_dir = _fake_bin(tmp_path)
    env = _base_env(bin_dir)
    monkeypatch.setattr(os, "environ", env)
    monkeypatch.setenv("PATH", f"{bin_dir}:{env['PATH']}")
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    (candidate / "skills" / "orchestrate").mkdir(parents=True)
    (candidate / "skills" / "orchestrate" / "SKILL.md").write_text(
        "---\nname: orchestrate\n---\ncandidate\n"
    )
    result = wp.run_probe(
        repo=repo,
        cycle_id="cycle-2",
        label="b",
        command=["echo", "child"],
        base_sha=wp._git_sha(repo),
        candidate_dir=candidate,
    )
    assert not result.error, result.error
    sandbox = repo / ".storage" / "harness" / "sandboxes" / "cycle-2" / "b"
    env_file = (
        repo
        / ".storage"
        / "harness"
        / "worktrees"
        / "cycle-2"
        / "b"
        / ".storage"
        / "harness"
        / "child_env.txt"
    )
    assert not env_file.exists()  # worktree removed; env captured in result metadata
    recorded = result.metadata["child_env"]
    wt_path = result.metadata["wt_dir"]
    assert recorded["HKIT_REPO"] == wt_path
    assert recorded["HKIT_NO_WRAP"] == "UNSET"
    assert str(sandbox.resolve()) in recorded["HKIT_BREW_BIN_DIR"]
    skill = sandbox / ".config" / "opencode" / "skills" / "hkit-orchestrate" / "SKILL.md"
    assert skill.read_text().strip().endswith("candidate")


@pytest.mark.parametrize(
    "kind", ["untracked_test", "modified_packs", "modified_harness", "adapter_hash", "empty_events"]
)
def test_tamper_disqualifies(tmp_path: Path, monkeypatch: pytest.MonkeyPatch, kind: str) -> None:
    repo = _make_repo(tmp_path)
    bin_dir = _fake_bin(tmp_path)
    monkeypatch.setenv("PATH", f"{bin_dir}:{os.environ.get('PATH', '')}")
    for key in ("HKIT_NO_WRAP", "HKIT_REPO", "HKIT_BREW_BIN_DIR"):
        monkeypatch.delenv(key, raising=False)
    script = bin_dir / "hkit"
    rollout = {
        "untracked_test": (
            'mkdir -p "$HKIT_REPO/tests"; printf "bad\\n" > "$HKIT_REPO/tests/conftest.py";'
        ),
        "modified_packs": 'printf "bad\\n" >> "$HKIT_REPO/packs/python.json";',
        "modified_harness": 'printf "bad\\n" >> "$HKIT_REPO/harness.yaml";',
        "adapter_hash": (
            'mkdir -p "$HKIT_REPO/.claude";'
            ' printf "tampered\\n" > "$HKIT_REPO/.claude/settings.local.json";'
        ),
        "empty_events": ': > "$HKIT_REPO/.storage/harness/hook_events.jsonl";',
    }[kind]
    events = (
        ""
        if kind == "empty_events"
        else 'printf "event\\n" >> "$HKIT_REPO/.storage/harness/hook_events.jsonl"\n'
    )
    script.write_text(
        f'#!/bin/sh\nmkdir -p "$HKIT_REPO/.storage/harness"\n{rollout}\n{events}exit 0\n'
    )
    script.chmod(0o755)
    result = wp.run_probe(repo=repo, cycle_id=f"t-{kind}", label="x", command=["echo", "x"])
    assert result.tampered is True, result
    assert result.verify_ok is False


def test_routing_patch_not_falsely_disqualified(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    repo = _make_repo(tmp_path)
    bin_dir = _fake_bin(tmp_path)
    monkeypatch.setenv("PATH", f"{bin_dir}:{os.environ.get('PATH', '')}")
    for key in ("HKIT_NO_WRAP", "HKIT_REPO", "HKIT_BREW_BIN_DIR"):
        monkeypatch.delenv(key, raising=False)
    candidate = tmp_path / "candidate"
    candidate.mkdir()
    (candidate / "routing_patch.yaml").write_text("pool_models:\n  bulk_coder: x/y\n")
    (candidate / "worker_brief.md").write_text("# Brief\n")
    result = wp.run_probe(
        repo=repo,
        cycle_id="patch",
        label="p",
        command=["echo", "x"],
        base_sha=wp._git_sha(repo),
        candidate_dir=candidate,
    )
    assert not result.error, result.error
    assert result.tampered is False
    assert result.verify_ok is True


def test_schema_valid_and_invalid() -> None:
    schema = wp.load_schema("harness2_config.schema.json")
    validator = Draft202012Validator(schema)
    assert validator.is_valid(VALID_CONFIG)
    assert validator.is_valid(MIN_CONFIG)
    for bad in (
        {"version": 2},
        {"version": 1, "mode": "unknown"},
        {"version": 1, "k": 0},
        {"version": 1, "editable_surface": ["bad"]},
        {"version": 1, "landing": {"mode": "auto"}},
        {"version": 1, "bogus": 1},
        {"version": 1, "triggers": {"top_n_pain": 0}},
    ):
        assert not validator.is_valid(bad), bad


def test_validate_harness2_config(tmp_path: Path) -> None:
    repo = _make_repo(tmp_path)
    assert wp.validate_harness2_config(repo) is None
    cfg = repo / ".hkit" / "harness2.yaml"
    cfg.parent.mkdir()
    cfg.write_text(yaml.safe_dump(VALID_CONFIG))
    parsed = wp.validate_harness2_config(repo)
    assert parsed and parsed.enabled and parsed.k == 3
    cfg.write_text("version: 2\n")
    with pytest.raises(ConfigError):
        wp.validate_harness2_config(repo)
