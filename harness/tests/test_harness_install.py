"""Behavioral tests for `make harness-install` / `make harness-uninstall` (GOV-004 §2, D3).

Covers the owner-required contract:
  * install is non-interactive and idempotent (second run: no-op, exit 0, identical tree),
  * install works from the root of a linked git worktree, where `.git` is a file and the
    hooks dir must be resolved via `git rev-parse --git-path hooks` (which also honors
    `core.hooksPath`),
  * uninstall removes exactly what install created and never touches user files such as
    `.claude/settings.local.json`,
  * with no `node` on PATH, install still generates the agent config and warns instead of failing.

These tests deliberately mutate only gitignored, generated state (`.claude/`, `.opencode/`,
git hook shims carrying the harness marker).
"""

from __future__ import annotations

import hashlib
import os
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "harness"
CANONICAL_SKILLS = HARNESS / "skills"
AGENT_SETTINGS = HARNESS / "agent-settings.json"

MAKE = shutil.which("make")


def _make(
    target: str, cwd: Path, env: dict[str, str] | None = None, timeout: int = 120
) -> subprocess.CompletedProcess[str]:
    assert MAKE is not None
    return subprocess.run(
        [MAKE, "--no-print-directory", target],
        cwd=cwd,
        capture_output=True,
        text=True,
        timeout=timeout,
        env=env,
    )


def _digest_generated(root: Path) -> str:
    """A stable digest of the generated agent config (content-addressed, order-independent)."""
    h = hashlib.sha256()
    for runtime in (".claude", ".opencode"):
        base = root / runtime
        files = sorted(p for p in base.rglob("*") if p.is_file()) if base.exists() else []
        for path in files:
            h.update(str(path.relative_to(root)).encode())
            h.update(path.read_bytes())
    return h.hexdigest()


def _skill_names() -> list[str]:
    return sorted(p.name for p in CANONICAL_SKILLS.iterdir() if p.is_dir())


def _fresh_install_state(root: Path) -> None:
    """Start from the pristine (nothing generated) state, so "first run generates" is testable
    even when the developer already ran `make harness-install`."""
    removed = _make("harness-uninstall", root)
    assert removed.returncode == 0, removed.stdout + removed.stderr


@pytest.mark.skipif(MAKE is None, reason="make not installed")
def test_harness_install_is_idempotent_second_run_is_a_noop() -> None:
    _fresh_install_state(ROOT)
    first = _make("harness-install", ROOT)
    assert first.returncode == 0, first.stdout + first.stderr
    digest_one = _digest_generated(ROOT)

    second = _make("harness-install", ROOT)
    assert second.returncode == 0, second.stdout + second.stderr
    assert _digest_generated(ROOT) == digest_one, "second harness-install must not change the generated tree"
    assert "harness already installed (no changes)" in second.stdout, second.stdout
    assert "[harness] generated" not in second.stdout, second.stdout

    # The generated settings are a byte-copy of the committed canonical source.
    generated = ROOT / ".claude" / "settings.json"
    assert generated.exists()
    assert generated.read_bytes() == AGENT_SETTINGS.read_bytes()
    # A short summary was printed.
    assert "[harness] generated" in first.stdout


@pytest.mark.skipif(MAKE is None, reason="make not installed")
@pytest.mark.skipif(shutil.which("git") is None, reason="git not installed")
@pytest.mark.skipif(shutil.which("node") is None, reason="node required to install git shims")
def test_harness_install_works_inside_a_linked_worktree_and_respects_hooks_path(tmp_path: Path) -> None:
    """A linked worktree has a `.git` FILE; install must resolve its hooks dir via git, not by guesswork."""
    wt = tmp_path / "linked-wt"

    def git(*args: str, check: bool = True) -> subprocess.CompletedProcess[str]:
        return subprocess.run(["git", *args], capture_output=True, text=True, check=check)

    # `git config` in a linked worktree writes the shared repo config, so restore it afterwards.
    prior_hooks_path = subprocess.run(
        ["git", "config", "--get", "core.hooksPath"], capture_output=True, text=True
    ).stdout.strip()

    def restore_hooks_path() -> None:
        if prior_hooks_path:
            git("config", "core.hooksPath", prior_hooks_path)
        else:
            git("config", "--unset", "core.hooksPath", check=False)

    try:
        assert git("worktree", "add", "--detach", str(wt), "HEAD").returncode == 0
        assert (wt / ".git").is_file(), "a linked worktree root must have a .git file, not a directory"

        # Simulate the committed post-extraction layout in the worktree (the working tree of
        # this branch is exactly what gets committed; HEAD may already contain harness/).
        shutil.copy(ROOT / "Makefile", wt / "Makefile")
        shutil.copytree(HARNESS, wt / "harness", dirs_exist_ok=True)

        # core.hooksPath must be honored: `git rev-parse --git-path hooks` resolves to it.
        custom_hooks = tmp_path / "custom-hooks"
        assert git("-C", str(wt), "config", "core.hooksPath", str(custom_hooks)).returncode == 0
        resolved = subprocess.run(
            ["git", "-C", str(wt), "rev-parse", "--git-path", "hooks"], capture_output=True, text=True, check=True
        ).stdout.strip()
        assert Path(resolved).resolve() == custom_hooks.resolve()

        installed = _make("harness-install", wt)
        assert installed.returncode == 0, installed.stdout + installed.stderr

        # Agent config generated from the canonical sources, inside the worktree.
        assert (wt / ".claude" / "settings.json").read_bytes() == AGENT_SETTINGS.read_bytes()
        for name in _skill_names():
            assert (wt / ".claude" / "skills" / name / "SKILL.md").read_bytes() == (
                CANONICAL_SKILLS / name / "SKILL.md"
            ).read_bytes(), name
            assert (wt / ".opencode" / "skills" / name / "SKILL.md").exists(), name

        # Git shims landed in the core.hooksPath dir, never in the main repo's hooks dir.
        for hook in ("pre-commit", "pre-push"):
            shim = custom_hooks / hook
            assert shim.is_file(), f"missing {shim}"
            shim_text = shim.read_text(encoding="utf-8")
            assert "Managed by harness/hooks/install.ts" in shim_text
            assert f"harness/hooks/{hook}.ts" in shim_text

        # A second install is a true no-op: it says so and changes nothing on disk.
        digest_one = _digest_generated(wt)
        shim_digest_one = {hook: (custom_hooks / hook).read_bytes() for hook in ("pre-commit", "pre-push")}
        reinstalled = _make("harness-install", wt)
        assert reinstalled.returncode == 0, reinstalled.stdout + reinstalled.stderr
        assert "harness already installed (no changes)" in reinstalled.stdout, reinstalled.stdout
        assert "[harness] generated" not in reinstalled.stdout, reinstalled.stdout
        assert "[harness] git shims" not in reinstalled.stdout, reinstalled.stdout
        assert _digest_generated(wt) == digest_one
        for hook, content in shim_digest_one.items():
            assert (custom_hooks / hook).read_bytes() == content, hook

        # Uninstall removes the generated directories entirely when nothing user-owned is left.
        uninstalled = _make("harness-uninstall", wt)
        assert uninstalled.returncode == 0, uninstalled.stdout + uninstalled.stderr
        assert not (wt / ".claude").exists()
        assert not (wt / ".opencode").exists()
        assert not (custom_hooks / "pre-commit").exists()
        assert not (custom_hooks / "pre-push").exists()

        # User files survive a re-install and keep their directories alive across an uninstall.
        installed_again = _make("harness-install", wt)
        assert installed_again.returncode == 0, installed_again.stdout + installed_again.stderr
        (wt / ".claude" / "settings.local.json").write_text('{"permits": []}\n', encoding="utf-8")
        user_skill = wt / ".claude" / "skills" / "extra-user-skill" / "SKILL.md"
        user_skill.parent.mkdir(parents=True, exist_ok=True)
        user_skill.write_text("---\nname: extra-user-skill\n---\nmine\n", encoding="utf-8")
        reinstalled = _make("harness-install", wt)
        assert reinstalled.returncode == 0, reinstalled.stdout + reinstalled.stderr
        assert (wt / ".claude" / "settings.local.json").exists()
        assert user_skill.exists()

        # Uninstall removes exactly what install created; user files stay.
        uninstalled = _make("harness-uninstall", wt)
        assert uninstalled.returncode == 0, uninstalled.stdout + uninstalled.stderr
        assert not (wt / ".claude" / "settings.json").exists()
        for name in _skill_names():
            assert not (wt / ".claude" / "skills" / name).exists(), name
            assert not (wt / ".opencode" / "skills" / name).exists(), name
        assert (wt / ".claude" / "settings.local.json").exists()
        assert user_skill.exists()
        # ... and never deletes a directory a user file still needs.
        assert (wt / ".claude").is_dir()
        assert not (wt / ".opencode").exists()
        assert not (custom_hooks / "pre-commit").exists()
        assert not (custom_hooks / "pre-push").exists()
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", str(wt)], capture_output=True, text=True)
        restore_hooks_path()


@pytest.mark.skipif(MAKE is None, reason="make not installed")
def test_harness_install_survives_a_missing_node_and_still_generates_agent_config() -> None:
    """D3 robustness: no node on PATH -> config is still generated, the hook step warns, exit 0."""
    restricted = {k: v for k, v in os.environ.items() if k != "PATH"}
    restricted["PATH"] = "/usr/bin:/bin"  # make, git, cp, ls live here; node does not.
    if shutil.which("node", path=restricted["PATH"]) is not None:
        pytest.skip("could not build a node-free PATH on this machine")

    _fresh_install_state(ROOT)
    result = _make("harness-install", ROOT, env=restricted)
    assert result.returncode == 0, result.stdout + result.stderr
    assert "[harness] generated" in result.stdout
    assert "node not on PATH" in result.stdout
    # The generated config is complete even though the hook step was skipped.
    assert (ROOT / ".claude" / "settings.json").read_bytes() == AGENT_SETTINGS.read_bytes()
    for name in _skill_names():
        assert (ROOT / ".claude" / "skills" / name / "SKILL.md").read_bytes() == (
            CANONICAL_SKILLS / name / "SKILL.md"
        ).read_bytes(), name

    # Leave the checkout as we found it (hooks installed) for later commits.
    restored = _make("harness-install", ROOT)
    assert restored.returncode == 0, restored.stdout + restored.stderr
