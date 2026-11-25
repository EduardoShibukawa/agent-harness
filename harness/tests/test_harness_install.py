"""Canonical harness contract tests (no Makefile, no legacy `harness/hooks/`).

The harness is installed by `hkit install-user` / `hkit attach`, not by a Makefile
or a TypeScript hook installer. These tests guard the invariants that remain after
the legacy hooks layer was retired: no legacy hook directory, valid canonical skill
stubs and agent settings, and generated agent config that is never committed.
"""

from __future__ import annotations

import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "harness"
CANONICAL_SKILLS = HARNESS / "skills"
AGENT_SETTINGS = HARNESS / "agent-settings.json"


def test_legacy_harness_hooks_retired() -> None:
    """`harness/hooks/` and shell git hooks are fully deleted (True Deletion, A6)."""
    assert not (HARNESS / "hooks").exists()
    assert not (ROOT / ".githooks").exists()


def test_canonical_skills_have_valid_stubs() -> None:
    """Every canonical skill ships a non-empty SKILL.md; agent settings are valid JSON."""
    skills = [p for p in CANONICAL_SKILLS.iterdir() if p.is_dir()]
    assert skills, f"no canonical skills found under {CANONICAL_SKILLS}"
    for skill in skills:
        stub = skill / "SKILL.md"
        assert stub.is_file(), f"missing SKILL.md in {skill}"
        assert stub.read_text(encoding="utf-8").strip(), f"empty SKILL.md in {skill}"

    settings = json.loads(AGENT_SETTINGS.read_text(encoding="utf-8"))
    assert isinstance(settings, dict)


def test_generated_agent_dirs_not_tracked() -> None:
    """`.claude/` and `.opencode/` are generated + gitignored, never committed."""
    tracked = subprocess.run(
        ["git", "ls-files", ".claude", ".opencode"], cwd=ROOT, capture_output=True, text=True, timeout=15
    )
    assert tracked.returncode == 0, tracked.stderr
    assert tracked.stdout.strip() == "", f".claude/.opencode must be generated, not committed: {tracked.stdout.strip()}"

    gitignore = (ROOT / ".gitignore").read_text(encoding="utf-8")
    assert ".claude/" in gitignore and ".opencode/" in gitignore
