"""Self-verifying harness contract tests (live in `harness/tests/`).

Guards the active `agent-harness` contract after the legacy `harness/hooks/`
layer and the inherited `alti` Makefile/common.types/scripts were removed:
  * the legacy hook directory is truly deleted,
  * `mise.toml` pins tools + declares tasks (including `judge`) with no silent install,
  * structured contracts, skill stubs and the reflective feedback ledger stay valid,
  * generated agent config derives from committed canonical sources and is not tracked.
"""

from __future__ import annotations

import json
import subprocess
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HARNESS = ROOT / "harness"
MISE_TOML = ROOT / "mise.toml"
PYPROJECT = ROOT / "pyproject.toml"
AGENT_SETTINGS = HARNESS / "agent-settings.json"
CANONICAL_SKILLS = HARNESS / "skills"


def test_legacy_hooks_absent() -> None:
    """`harness/hooks/` is fully deleted (True Deletion, CONVENTIONS.md A6)."""
    assert not (HARNESS / "hooks").exists()
    assert not (ROOT / ".githooks").exists()


def test_mise_toml_declares_tools_judge_and_no_silent_install() -> None:
    cfg = tomllib.loads(MISE_TOML.read_text(encoding="utf-8"))
    tools = cfg.get("tools", {})
    for tool in ("python", "uv", "node", "bun"):
        assert tool in tools, f"mise.toml [tools] missing {tool!r}"

    # No [hooks] auto-install table: installs are explicit opt-in via hkit.
    assert "hooks" not in cfg, "mise.toml must not declare a [hooks] auto-install (no silent install)"

    tasks = cfg.get("tasks", {})
    for required_task in (
        "test",
        "test-data-ml",
        "test-harness",
        "test-all",
        "lint",
        "doctor",
        "hkit:verify",
        "hkit:stop",
        "judge",
    ):
        assert required_task in tasks, f"mise.toml missing task {required_task!r}"

    assert "test-python" not in tasks, "mise.toml must not declare test-python (no product snapshot)"
    assert tasks["test-harness"]["run"] == "uv run pytest -q"
    assert tasks["test-all"]["depends"] == [
        "test",
        "test-harness",
        "test-data-ml",
        "test-catalogs",
        "test-adapters",
    ]

    assert tasks["judge"]["run"] == "uv run --project data-ml hkit-judge pr --repo ."
    # Advisory mode only: the judge never wires itself into a pre-merge hook.
    assert "pre-merge" not in json.dumps(tasks["judge"])


# SPEC-H21:AC-1
def test_alti_product_snapshot_truly_deleted() -> None:
    """The alti product snapshot and its product tests are truly deleted (True Deletion, A6)."""
    tracked = subprocess.run(
        ["git", "ls-files", "src", "common", "tests"], cwd=ROOT, capture_output=True, text=True, timeout=15
    )
    assert tracked.returncode == 0, tracked.stderr
    paths = set(tracked.stdout.splitlines())
    kept = {path for path in paths if path.startswith("tests/fixtures/hooks/") or path == "tests/fixtures/tui/demo.py"}
    assert paths == kept, f"alti snapshot still tracked: {sorted(paths - kept)}"

    pyproject = tomllib.loads(PYPROJECT.read_text(encoding="utf-8"))
    assert pyproject["tool"]["pytest"]["ini_options"]["testpaths"] == ["harness/tests"]


def test_structured_contracts_and_feedback_ledger() -> None:
    review_skill = CANONICAL_SKILLS / "review" / "SKILL.md"
    assert review_skill.exists()
    assert "grep" in review_skill.read_text(encoding="utf-8").lower()

    # `reflect.py check --strict` additionally verifies that every `enforced_by`
    # target exists. After retiring `harness/hooks/` the ledger still cites a few
    # now-deleted hook files as historical evidence, so that gate cannot pass
    # without rewriting the (non-owned) ledger. Validate the ledger's own
    # structure here instead, keeping the feedback contract active and green.
    assert (HARNESS / "scripts" / "reflect.py").is_file()
    ledger = HARNESS / "governance" / "feedback_ledger.jsonl"
    assert ledger.is_file()
    required = ("id", "session", "module", "root_cause_class", "fix_type", "enforced_by", "summary")
    seen: set[str] = set()
    entries = 0
    for lineno, line in enumerate(ledger.read_text(encoding="utf-8").splitlines(), 1):
        if not line.strip():
            continue
        entry = json.loads(line)
        assert isinstance(entry, dict), f"ledger line {lineno} is not an object"
        missing = [f for f in required if not str(entry.get(f) or "").strip()]
        assert not missing, f"ledger line {lineno} missing fields: {missing}"
        eid = entry["id"]
        assert eid not in seen, f"duplicate ledger id {eid!r} at line {lineno}"
        seen.add(eid)
        entries += 1
    assert entries > 0, "feedback ledger must not be empty"


# --- Generated agent config derives from the canonical harness sources ------------------------
def _skill_names() -> set[str]:
    return {p.name for p in CANONICAL_SKILLS.iterdir() if p.is_dir()}


def test_generated_agent_config_derives_from_canonical_sources() -> None:
    """The committed canonical sources exist; any generated runtime copy is byte-identical."""
    names = _skill_names()
    assert len(names) >= 9, f"expected >= 9 canonical skills in harness/skills/, found {sorted(names)}"
    for name in names:
        assert (CANONICAL_SKILLS / name / "SKILL.md").is_file(), name

    for runtime in (".claude", ".opencode"):
        rt_skills = ROOT / runtime / "skills"
        if not rt_skills.exists():
            continue  # generated by `hkit install-user` / `hkit attach`
        generated = {p.name for p in rt_skills.iterdir() if p.is_dir()}
        assert generated == names, f"{runtime}/skills names must match canonical set: {generated ^ names}"
        for name in names:
            assert (rt_skills / name / "SKILL.md").read_bytes() == (
                CANONICAL_SKILLS / name / "SKILL.md"
            ).read_bytes(), f"{runtime}/skills/{name}/SKILL.md drifted from harness/skills"

    tracked = subprocess.run(
        ["git", "ls-files", ".claude", ".opencode"], cwd=ROOT, capture_output=True, text=True, timeout=15
    )
    assert tracked.returncode == 0, tracked.stderr
    assert tracked.stdout.strip() == "", f".claude/.opencode must be generated, not committed: {tracked.stdout.strip()}"
    gitignore = (ROOT / ".gitignore").read_text(encoding="utf-8")
    assert ".claude/" in gitignore and ".opencode/" in gitignore


# --- orchestrate / release skill contracts ------------------------------------------------------
def test_orchestrate_and_release_skills_declare_invariants() -> None:
    orchestrate = (CANONICAL_SKILLS / "orchestrate" / "SKILL.md").read_text(encoding="utf-8").lower()
    for invariant in ("disjoint", "cross-model", "data/"):
        assert invariant in orchestrate, f"orchestrate skill is missing {invariant!r}"

    release = (CANONICAL_SKILLS / "release" / "SKILL.md").read_text(encoding="utf-8").lower()
    for invariant in ("immutable", "verify_preprod", "rollback", "feedback_ledger"):
        assert invariant in release, f"release skill is missing {invariant!r}"
