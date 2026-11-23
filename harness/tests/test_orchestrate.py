"""Offline contract tests for `harness/scripts/orchestrate.py` and the `orchestrate` skill.

These tests never hit the network or `orca`: quota snapshots are supplied with `--input`,
and `check-diff` is driven with explicit `--files`. The canonical skill file lives in
`harness/skills/`; the `.claude/` and `.opencode/` copies are generated from it by
`make harness-install` and stay byte-identical to the canonical source.
"""

from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
from pathlib import Path

import types

import pytest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "harness" / "scripts" / "orchestrate.py"
CANONICAL_SKILL = ROOT / "harness" / "skills" / "orchestrate" / "SKILL.md"
CLAUDE_SKILL = ROOT / ".claude" / "skills" / "orchestrate" / "SKILL.md"
OPENCODE_SKILL = ROOT / ".opencode" / "skills" / "orchestrate" / "SKILL.md"


def run_cli(*args: str, stdin: str | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(SCRIPT), *args],
        input=stdin,
        capture_output=True,
        text=True,
        timeout=30,
        cwd=ROOT,
    )


def worker(
    worker_id: str,
    owns: list[str],
    *,
    role: str = "implementer",
    agent: str = "opencode",
    model: str = "cent-ai/deepseek-v4.1-flash-free",
    forbids: list[str] | None = None,
    oracle: list[str] | None = None,
) -> dict[str, object]:
    return {
        "id": worker_id,
        "role": role,
        "agent": agent,
        "model": model,
        "owns": owns,
        "forbids": ["data/"] if forbids is None else forbids,
        "oracle": [".venv/bin/pytest -q harness/tests/test_orchestrate.py"] if oracle is None else oracle,
    }


def plan(waves: list[dict[str, object]], *, name: str = "act-3-ux") -> dict[str, object]:
    return {"name": name, "base_ref": "main", "waves": waves}


def wave(wave_id: str, workers: list[dict[str, object]], *, parallel: bool | None = None) -> dict[str, object]:
    data: dict[str, object] = {"id": wave_id, "workers": workers}
    if parallel is not None:
        data["parallel"] = parallel
    return data


VALID_PLAN = plan(
    [
        wave(
            "wave-1",
            [
                worker("w1a", ["src/copilot/ui/css/tokens.css"]),
                worker("w1b", ["src/copilot/ui/js/main.js"]),
                worker("w1c", ["src/copilot/ui/js/sidebar.js"]),
            ],
        ),
        wave(
            "wave-2",
            [
                worker(
                    "v1",
                    [],
                    role="validator",
                    agent="antigravity",
                    model="gemini-3-pro",
                    oracle=["make pre-merge"],
                )
            ],
        ),
    ]
)


def write_json(tmp_path: Path, payload: object, name: str = "plan.json") -> Path:
    path = tmp_path / name
    path.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    return path


# --- A. CLI surface -----------------------------------------------------------------------------
def test_help_exits_zero() -> None:
    result = run_cli("--help")
    assert result.returncode == 0, result.stderr
    assert "validate-plan" in result.stdout
    assert "check-diff" in result.stdout
    assert "check-quotas" in result.stdout
    assert "render-brief" in result.stdout


def test_script_is_executable() -> None:
    assert SCRIPT.is_file()
    assert SCRIPT.stat().st_mode & 0o111


# --- B. validate-plan ---------------------------------------------------------------------------
def test_validate_plan_accepts_valid_multi_wave_plan(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli("validate-plan", str(path), "--json")
    assert result.returncode == 0, result.stderr
    body = json.loads(result.stdout)
    assert body["ok"] is True
    assert body["waves"] == 2
    assert body["implementers"] == ["w1a", "w1b", "w1c"]
    assert body["validators"] == ["v1"]
    assert body["errors"] == []


def test_validate_plan_rejects_exact_overlap(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["src/x.py"]), worker("b", ["src/x.py"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "overlaps" in result.stderr
    assert "src/x.py" in result.stderr


def test_validate_plan_rejects_directory_prefix_containment(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["src/copilot/"]), worker("b", ["src/copilot/agent.py"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "overlaps" in result.stderr
    assert "src/copilot/" in result.stderr


def test_validate_plan_rejects_glob_overlap(tmp_path: Path) -> None:
    glob_plan = plan([wave("wave-1", [worker("a", ["src/copilot/ui/*.js"]), worker("b", ["src/copilot/ui/main.js"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, glob_plan)))
    assert result.returncode == 1
    assert "overlaps" in result.stderr

    hooks_plan = plan([wave("wave-1", [worker("a", ["hooks/*.ts"]), worker("b", ["hooks/pre-*.ts"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, hooks_plan, "hooks.json")))
    assert result.returncode == 1
    assert "overlaps" in result.stderr


def test_validate_plan_allows_disjoint_globs_in_parallel(tmp_path: Path) -> None:
    good = plan(
        [
            wave(
                "wave-1",
                [worker("a", ["src/a/**"]), worker("b", ["src/b/**"])],
            ),
            wave("wave-2", [worker("v", [], role="validator", agent="claude", model="claude-sonnet-5")]),
        ]
    )
    result = run_cli("validate-plan", str(write_json(tmp_path, good)))
    assert result.returncode == 0, result.stderr


def test_validate_plan_rejects_data_in_owns(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["data/raw/accounts.csv"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "forbidden path/pattern" in result.stderr
    assert "ATR-D01" in result.stderr


def test_validate_plan_rejects_forbidden_storage_and_git_owns(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", [".storage/medallion/gold/x.parquet", ".git/config"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert ".storage/" in result.stderr


def test_validate_plan_rejects_missing_data_in_forbids(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["src/a.py"], forbids=["secrets/"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "must include" in result.stderr
    assert "data/" in result.stderr


def test_validate_plan_rejects_missing_oracle(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["src/a.py"], oracle=[])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "oracle" in result.stderr


def test_validate_plan_rejects_missing_owns_and_role(tmp_path: Path) -> None:
    bad_worker = {"id": "a", "role": "implementer", "agent": "opencode", "forbids": ["data/"], "oracle": ["true"]}
    bad = plan([wave("wave-1", [bad_worker])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "owns" in result.stderr


def test_validate_plan_rejects_missing_validator(tmp_path: Path) -> None:
    bad = plan([wave("wave-1", [worker("a", ["src/a.py"])])])
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "require at least one `validator`" in result.stderr


def test_validate_plan_rejects_same_id_validator(tmp_path: Path) -> None:
    bad = plan(
        [
            wave("wave-1", [worker("same", ["src/a.py"])]),
            wave("wave-2", [worker("same", [], role="validator", agent="antigravity", model="gemini-3-pro")]),
        ]
    )
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "duplicate worker id" in result.stderr


def test_validate_plan_rejects_same_model_family_validator(tmp_path: Path) -> None:
    bad = plan(
        [
            wave("wave-1", [worker("a", ["src/a.py"])]),
            wave(
                "wave-2",
                [worker("v", [], role="validator", agent="opencode", model="deepseek-v3.2")],
            ),
        ]
    )
    result = run_cli("validate-plan", str(write_json(tmp_path, bad)))
    assert result.returncode == 1
    assert "different model family" in result.stderr


def test_validate_plan_accepts_documented_cross_model_override(tmp_path: Path) -> None:
    validator = worker("v", [], role="validator", agent="opencode", model="deepseek-v3.2")
    validator["cross_model"] = "documented: second session, independent context, same vendor"
    good = plan([wave("wave-1", [worker("a", ["src/a.py"])]), wave("wave-2", [validator])])
    result = run_cli("validate-plan", str(write_json(tmp_path, good)))
    assert result.returncode == 0, result.stderr


# --- C. check-diff ------------------------------------------------------------------------------
def test_check_diff_passes_inside_owns(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli(
        "check-diff",
        "--plan",
        str(path),
        "--worker",
        "w1a",
        "--files",
        "src/copilot/ui/css/tokens.css",
    )
    assert result.returncode == 0, result.stderr
    assert "OK" in result.stdout


def test_check_diff_rejects_outside_owns(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli(
        "check-diff",
        "--plan",
        str(path),
        "--worker",
        "w1a",
        "--files",
        "src/copilot/ui/css/tokens.css",
        "src/copilot/agent.py",
    )
    assert result.returncode == 1
    assert "outside worker's" in result.stderr
    assert "src/copilot/agent.py" in result.stderr


def test_check_diff_rejects_data_even_when_owned(tmp_path: Path) -> None:
    rogue = plan([wave("wave-1", [worker("a", ["data/"])])])
    path = write_json(tmp_path, rogue, "rogue.json")
    result = run_cli("check-diff", "--plan", str(path), "--worker", "a", "--files", "data/raw/accounts.csv")
    assert result.returncode == 1
    assert "forbidden path" in result.stderr
    assert "ATR-D01" in result.stderr


def test_check_diff_honours_forbids(tmp_path: Path) -> None:
    scoped = plan([wave("wave-1", [worker("a", ["src/"], forbids=["data/", "src/legacy/"])])])
    path = write_json(tmp_path, scoped, "scoped.json")
    result = run_cli("check-diff", "--plan", str(path), "--worker", "a", "--files", "src/legacy/old.py")
    assert result.returncode == 1
    assert "matches worker `forbids`" in result.stderr


def test_check_diff_literal_directory_owns_accepts_nested_file(tmp_path: Path) -> None:
    scoped = plan([wave("wave-1", [worker("a", ["src/copilot/"]), worker("b", ["src/other/x.py"])])])
    path = write_json(tmp_path, scoped, "dir.json")
    result = run_cli("check-diff", "--plan", str(path), "--worker", "a", "--files", "src/copilot/agent.py")
    assert result.returncode == 0, result.stderr


def test_check_diff_unknown_worker_exits_nonzero(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli("check-diff", "--plan", str(path), "--worker", "nope", "--files", "src/x.py")
    assert result.returncode != 0
    assert "not found" in result.stderr


def test_changed_files_diffs_against_merge_base_not_branch_tip(monkeypatch: pytest.MonkeyPatch) -> None:
    """The git-derived check-diff path compares from `merge-base`, so base-branch commits that landed
    while the worker was in flight are not misattributed to the worker."""
    spec = importlib.util.spec_from_file_location("orch", SCRIPT)
    assert spec is not None and spec.loader is not None
    orch = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(orch)

    calls: list[list[str]] = []

    def fake_run(cmd: list[str], **_kwargs: object) -> types.SimpleNamespace:
        calls.append(cmd)
        if cmd[:2] == ["git", "merge-base"]:
            return types.SimpleNamespace(returncode=0, stdout="deadbeef\n", stderr="")
        if cmd[:2] == ["git", "diff"]:
            return types.SimpleNamespace(returncode=0, stdout="src/a.py\n", stderr="")
        if cmd[:2] == ["git", "status"]:
            return types.SimpleNamespace(returncode=0, stdout="", stderr="")
        raise AssertionError(f"unexpected command: {cmd}")

    monkeypatch.setattr(orch.subprocess, "run", fake_run)
    assert orch._git_changed_files("main") == ["src/a.py"]
    assert calls[0] == ["git", "merge-base", "main", "HEAD"]
    assert calls[1] == ["git", "diff", "--name-only", "deadbeef"]


# --- D. check-quotas ----------------------------------------------------------------------------
QUOTA_SNAPSHOT = {
    "ok": True,
    "result": {
        "rateLimits": {
            "claude": {
                "provider": "claude",
                "status": "error",
                "session": {"usedPercent": 100, "windowMinutes": 300},
                "weekly": {"usedPercent": 55, "windowMinutes": 10080},
            },
            "codex": {
                "provider": "codex",
                "status": "ok",
                "session": {"usedPercent": 85, "windowMinutes": 300},
                "weekly": None,
            },
            "antigravity": {
                "provider": "antigravity",
                "status": "ok",
                "session": {"usedPercent": 44, "windowMinutes": 300},
                "weekly": {"usedPercent": 100, "windowMinutes": 10080},
                "buckets": [
                    {
                        "name": "Gemini Models · Five Hour",
                        "group": "Gemini Models",
                        "windowMinutes": 300,
                        "usedPercent": 44,
                    },
                    {
                        "name": "Gemini Models · Weekly",
                        "group": "Gemini Models",
                        "windowMinutes": 10080,
                        "usedPercent": 75,
                    },
                    {
                        "name": "Claude and GPT models",
                        "group": "Claude and GPT models",
                        "windowMinutes": 10080,
                        "usedPercent": 100,
                    },
                ],
            },
        }
    },
}


def test_check_quotas_recommends_opencode_and_antigravity_gemini(tmp_path: Path) -> None:
    path = write_json(tmp_path, QUOTA_SNAPSHOT, "quota.json")
    result = run_cli("check-quotas", "--input", str(path), "--json")
    assert result.returncode == 0, result.stderr
    body = json.loads(result.stdout)

    assert body["primary"]["agent"] == "opencode"
    assert body["primary"]["model"] == "cent-ai/deepseek-v4.1-flash-free"
    assert body["primary"]["cost"] == "$0"
    assert set(body["primary"]["recommended_for"]) == {"implementation", "verify-and-merge"}

    invariants = " ".join(body["primary"]["invariants"])
    assert "orca worktree create" in invariants
    assert "--effort" in invariants
    assert "opencode2" in invariants

    assert body["validator"]["provider"] == "antigravity"
    assert body["validator"]["family"] == "gemini"
    assert "Gemini Models" in (body["validator"]["bucket"] or "")

    by_provider = {candidate["provider"]: candidate for candidate in body["candidates"]}
    assert by_provider["claude"]["available"] is False
    assert by_provider["codex"]["available"] is True

    warnings = " ".join(body["warnings"])
    assert "claude" in warnings
    assert "Claude and GPT models" in warnings
    assert "100% >= threshold 90%" in warnings


def test_check_quotas_blocks_entire_bucket_group_when_any_window_is_exhausted(tmp_path: Path) -> None:
    """A group's exhausted 5-hour window must block its lower-usage weekly window too."""
    snapshot = {
        "ok": True,
        "result": {
            "rateLimits": {
                "antigravity": {
                    "provider": "antigravity",
                    "status": "ok",
                    "buckets": [
                        {
                            "name": "Gemini Models · Five Hour",
                            "group": "Gemini Models",
                            "windowMinutes": 300,
                            "usedPercent": 91,
                        },
                        {
                            "name": "Gemini Models · Weekly",
                            "group": "Gemini Models",
                            "windowMinutes": 10080,
                            "usedPercent": 66,
                        },
                    ],
                },
                "claude": {
                    "provider": "claude",
                    "status": "ok",
                    "session": {"usedPercent": 100, "windowMinutes": 300},
                },
                "codex": {
                    "provider": "codex",
                    "status": "ok",
                    "session": {"usedPercent": 85, "windowMinutes": 300},
                },
            }
        },
    }
    path = write_json(tmp_path, snapshot, "group-quota.json")
    result = run_cli("check-quotas", "--input", str(path), "--json")
    assert result.returncode == 0, result.stderr
    body = json.loads(result.stdout)

    assert body["validator"]["provider"] == "codex"
    by_provider = {candidate["provider"]: candidate for candidate in body["candidates"]}
    assert by_provider["antigravity"]["available"] is False
    assert by_provider["claude"]["available"] is False
    assert by_provider["codex"]["available"] is True

    antigravity_buckets = body["providers"]["antigravity"]["buckets"]
    assert all(bucket["blocked"] for bucket in antigravity_buckets)
    assert any(bucket.get("group_blocked") for bucket in antigravity_buckets)
    assert any("bucket group 'Gemini Models' blocked" in warning for warning in body["warnings"])


def test_check_quotas_text_mode_mentions_invariants(tmp_path: Path) -> None:
    path = write_json(tmp_path, QUOTA_SNAPSHOT, "quota.json")
    result = run_cli("check-quotas", "--input", str(path))
    assert result.returncode == 0, result.stderr
    assert "cent-ai/deepseek-v4.1-flash-free" in result.stdout
    assert "worktree create" in result.stdout
    assert "Recommend" in result.stdout or "Recommended" in result.stdout


def test_check_quotas_reads_stdin() -> None:
    result = run_cli("check-quotas", "--input", "-", "--json", stdin=json.dumps(QUOTA_SNAPSHOT))
    assert result.returncode == 0, result.stderr
    body = json.loads(result.stdout)
    assert body["validator"]["provider"] == "antigravity"


def test_check_quotas_threshold_can_block_all_cross_model_validators(tmp_path: Path) -> None:
    path = write_json(tmp_path, QUOTA_SNAPSHOT, "quota.json")
    result = run_cli("check-quotas", "--input", str(path), "--threshold", "40", "--json")
    assert result.returncode == 1
    body = json.loads(result.stdout)
    assert body["validator"] is None


def test_check_quotas_missing_input_is_usage_error() -> None:
    result = run_cli("check-quotas")
    assert result.returncode == 2
    assert "--input" in result.stderr


# --- E. render-brief ----------------------------------------------------------------------------
def test_render_brief_implementer_contains_contract(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli("render-brief", "--plan", str(path), "--worker", "w1a")
    assert result.returncode == 0, result.stderr
    text = result.stdout

    assert "# Worker Brief — w1a" in text
    assert "act-3-ux" in text
    assert "wave-1" in text
    assert "`opencode`" in text
    assert "cent-ai/deepseek-v4.1-flash-free" in text
    assert "src/copilot/ui/css/tokens.css" in text
    assert "data/" in text
    assert "ATR-D01" in text
    assert ".venv/bin/pytest -q harness/tests/test_orchestrate.py" in text
    assert "--no-verify" in text
    assert "worker_done" in text


def test_render_brief_validator_adds_review_obligations(tmp_path: Path) -> None:
    path = write_json(tmp_path, VALID_PLAN)
    result = run_cli("render-brief", "--plan", str(path), "--worker", "v1")
    assert result.returncode == 0, result.stderr
    text = result.stdout

    assert "review/SKILL.md" in text
    assert "Zero source-grep" in text
    assert "Behavioral evidence" in text
    assert "cross_phase_contract_mismatch" in text
    assert "make pre-merge" in text
    assert "data/" in text


# --- F. Skill parity ----------------------------------------------------------------------------
def test_orchestrate_skill_canonical_source_exists_and_generated_copies_match() -> None:
    """The committed canonical skill exists; any generated runtime copy is byte-identical to it."""
    assert CANONICAL_SKILL.is_file()
    for generated in (CLAUDE_SKILL, OPENCODE_SKILL):
        if generated.exists():
            assert generated.read_bytes() == CANONICAL_SKILL.read_bytes(), generated


def test_orchestrate_skill_frontmatter_and_rules() -> None:
    text = CANONICAL_SKILL.read_text(encoding="utf-8")
    assert text.startswith("---\nname: orchestrate\n")
    assert "description:" in text.split("---", 2)[1]
    for requirement in (
        "validate-plan",
        "check-quotas",
        "check-diff",
        "orca worktree create",
        "cent-ai/deepseek-v4.1-flash-free",
        "opencode2",
        "--effort",
        "different model family",
        "review/SKILL.md",
        "cross_phase_contract_mismatch",
        "worker_done",
        "--no-verify",
        "ATR-D01",
    ):
        assert requirement in text, f"skill is missing required rule: {requirement}"


@pytest.mark.parametrize("provider", ["antigravity", "claude", "codex"])
def test_quota_snapshot_mentions_each_cross_model_family(provider: str) -> None:
    body = json.loads(run_cli("check-quotas", "--input", "-", "--json", stdin=json.dumps(QUOTA_SNAPSHOT)).stdout)
    assert provider in {candidate["provider"] for candidate in body["candidates"]}
