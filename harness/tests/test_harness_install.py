"""Canonical harness contract tests (no Makefile, no legacy `harness/hooks/`).

The harness is installed by `hkit install-user` / `hkit attach`, not by a Makefile
or a TypeScript hook installer. These tests guard the invariants that remain after
the legacy hooks layer was retired: no legacy hook directory, valid canonical skill
stubs and agent settings, and generated agent config that is never committed.
"""

from __future__ import annotations

import importlib.util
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


# SPEC-H21:AC-2
def test_alti_only_harness_scripts_retired() -> None:
    """The alti-only scripts/Makefiles are gone and the validator brief names no deleted script."""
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
    ]
    for path in deleted:
        assert not (ROOT / path).exists(), f"alti-only path still present: {path}"

    spec = importlib.util.spec_from_file_location("orch", ROOT / "harness" / "scripts" / "orchestrate.py")
    assert spec is not None and spec.loader is not None
    orch = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(orch)
    brief = orch.render_brief({"name": "p"}, {"id": "v", "role": "validator"}, "w1")
    for stale in ("verify.py", "statechart.py", "make sync"):
        assert stale not in brief, f"validator brief still names deleted tool: {stale}"
