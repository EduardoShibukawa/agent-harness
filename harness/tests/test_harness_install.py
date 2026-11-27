"""Canonical harness contract tests (no Makefile, no legacy `harness/hooks/`).

The harness is installed by `hkit install-user` / `hkit attach`, not by a Makefile
or a TypeScript hook installer. These tests guard the invariants that remain after
the legacy hooks layer and the alti-era delivery harness were retired: no legacy
hook directory and generated agent config that is never committed.
"""

from __future__ import annotations

import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "harness"


def test_legacy_harness_hooks_retired() -> None:
    """`harness/hooks/` and shell git hooks are fully deleted (True Deletion, A6)."""
    assert not (HARNESS / "hooks").exists()
    assert not (ROOT / ".githooks").exists()


def test_generated_agent_dirs_not_tracked() -> None:
    """`.claude/` and `.opencode/` are generated + gitignored, never committed."""
    tracked = subprocess.run(
        ["git", "ls-files", ".claude", ".opencode"], cwd=ROOT, capture_output=True, text=True, timeout=15
    )
    assert tracked.returncode == 0, tracked.stderr
    assert tracked.stdout.strip() == "", f".claude/.opencode must be generated, not committed: {tracked.stdout.strip()}"

    gitignore = (ROOT / ".gitignore").read_text(encoding="utf-8")
    assert ".claude/" in gitignore and ".opencode/" in gitignore


# SPEC-H21:AC-2
# SPEC-H22:AC-1
def test_alti_only_harness_scripts_retired() -> None:
    """The alti-era delivery harness is no longer tracked by Git."""
    deleted = [
        "harness/scripts/statechart.py",
        "harness/scripts/run_langfuse_eval.py",
        "harness/scripts/setup_langfuse_evals.py",
        "harness/scripts/ui_smoke.py",
        "harness/scripts/ui_smoke_measure.py",
        "harness/scripts/ui_smoke_scenarios.py",
        "harness/scripts/verify.py",
        "harness/tests/test_verify_ui_flag.py",
        "harness.mk",
        "harness/harness.mk",
        "harness/fixtures",
        "harness/scripts",
        "harness/skills",
        "harness/governance",
        "harness/agent-settings.json",
    ]
    tracked = subprocess.run(["git", "ls-files", "--", *deleted], cwd=ROOT, capture_output=True, text=True, timeout=15)
    assert tracked.returncode == 0, tracked.stderr
    assert tracked.stdout.strip() == "", f"alti-era paths still tracked: {tracked.stdout.strip()}"
