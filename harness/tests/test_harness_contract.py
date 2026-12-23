"""Self-verifying harness contract tests (live in `harness/tests/`).

Guards the active `agent-harness` contract after the legacy `harness/hooks/`
layer and the inherited `alti` Makefile/common.types/scripts were removed:
  * the legacy hook directory is truly deleted,
  * `mise.toml` pins tools + declares tasks (including `judge`) with no silent install,
  * the alti product snapshot is truly deleted.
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
        "spec-status",
        "spec-check",
        "workshop:check",
        "cavaco:check",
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
    kept = {
        path
        for path in paths
        if path.startswith(
            ("tests/fixtures/hooks/", "tests/fixtures/intents/", "tests/fixtures/autoresearch/", "tests/fixtures/pr_artifacts/", "tests/fixtures/model_config/")
        )
        or path == "tests/fixtures/tui/demo.py"
    }
    assert paths == kept, f"alti snapshot still tracked: {sorted(paths - kept)}"

    pyproject = tomllib.loads(PYPROJECT.read_text(encoding="utf-8"))
    assert pyproject["tool"]["pytest"]["ini_options"]["testpaths"] == ["harness/tests"]


# SPEC-H61:AC-1
def test_layer_boundary_is_documented() -> None:
    """The harness/orchestrator/ADLC ownership boundary is recorded in SPEC-H61."""
    spec = ROOT / "docs" / "apps" / "orchestrator" / "specs" / "SPEC-H61-orchestrator-adlc.md"
    text = spec.read_text(encoding="utf-8")
    for marker in ("## 2. Layer ownership", "Harness (`hkit`)", "Orchestrator / agents", "ADLC / SDLC"):
        assert marker in text, f"SPEC-H61 boundary missing {marker!r}"
    assert "Dependency direction" in text


# SPEC-H61:AC-5
def test_harness_core_has_no_orchestrator_dependency() -> None:
    """hkit crates never depend on the orchestrator; the orchestrator calls hkit by CLI."""
    for cargo in (ROOT / "crates" / "hkit-core" / "Cargo.toml", ROOT / "crates" / "hkit-cli" / "Cargo.toml"):
        manifest = cargo.read_text(encoding="utf-8")
        assert "projects/orchestrator" not in manifest, cargo
        assert "workshop" not in manifest.lower(), cargo

    for source in (ROOT / "crates").rglob("*.rs"):
        for line in source.read_text(encoding="utf-8").splitlines():
            stripped = line.strip()
            if stripped.startswith(("use ", "extern crate ")):
                assert "workshop" not in stripped.lower(), f"{source}: {stripped}"
                assert "orchestrator/" not in stripped.lower(), f"{source}: {stripped}"

    orchestrator_client = (
        ROOT / "projects" / "orchestrator" / "lib" / "workshop" / "harness" / "hkit.ex"
    ).read_text(encoding="utf-8")
    assert "MuonTrap" in orchestrator_client and '"verify"' in orchestrator_client


# SPEC-H64:AC-1
def test_ci_workflow_required_checks_and_triggers() -> None:
    """PR CI triggers on pull_request and merge_group with pinned mise tooling."""
    import re

    ci = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
    assert "pull_request:" in ci and "merge_group:" in ci
    assert "jdx/mise-action@" in ci
    assert "mise run test-all" in ci
    assert "hkit verify" in ci
    for line in ci.splitlines():
        if "uses:" in line:
            assert re.search(r"@[0-9a-f]{40}\b", line), f"unpinned action: {line}"


# SPEC-H64:AC-7
def test_mise_toolchain_and_ci_cover_bun_and_no_inline_shell() -> None:
    """mise pins bun and CI covers adapter/catalog bun tasks without inline shell."""
    import tomllib

    mise = tomllib.loads((ROOT / "mise.toml").read_text(encoding="utf-8"))
    assert "bun" in mise.get("tools", {})
    tasks = mise.get("tasks", {})
    assert set(tasks["test-all"]["depends"]) >= {"test-catalogs", "test-adapters"}
    for name, spec in tasks.items():
        run = spec.get("run")
        commands = [run] if isinstance(run, str) else (run or [])
        for cmd in commands:
            assert "sh -c" not in cmd and "bash -c" not in cmd, (name, cmd)
