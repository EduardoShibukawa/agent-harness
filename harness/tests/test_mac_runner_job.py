"""Contract tests for scripts/mac_runner_job.ts (agent-harness jobs on the Mac runner).

Only the plan is exercised (`--plan` runs nothing); the real run needs the Mac.
"""

import json
import os
import shutil
import subprocess
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts" / "mac_runner_job.ts"

pytestmark = pytest.mark.skipif(shutil.which("bun") is None, reason="bun not on PATH")


def plan(job: str, tmp_path: Path, **env: str) -> subprocess.CompletedProcess[str]:
    full_env = {k: v for k, v in os.environ.items() if not k.startswith("AH_")}
    full_env.update(env)
    return subprocess.run(
        ["bun", str(SCRIPT), job, str(tmp_path / "out"), "--plan"],
        cwd=ROOT,
        env=full_env,
        capture_output=True,
        text=True,
        timeout=60,
    )


def test_verify_builds_hkit_then_runs_the_ci_verify(tmp_path: Path) -> None:
    run = plan("verify", tmp_path, CARGO_TARGET_DIR=str(tmp_path / "t"))
    assert run.returncode == 0, run.stderr
    steps = json.loads(run.stdout)
    assert [s["name"] for s in steps] == ["build-hkit", "verify"]
    assert steps[1]["cmd"] == [
        str(tmp_path / "t" / "release" / "hkit"),
        "verify",
        "--diff",
        "--ratchet",
        "--layer",
        "all",
        "--repo",
        ".",
    ]


def test_doctor_plan(tmp_path: Path) -> None:
    run = plan("doctor", tmp_path)
    assert run.returncode == 0, run.stderr
    assert [s["name"] for s in json.loads(run.stdout)] == ["build-hkit", "doctor"]


def test_dogfood_runs_the_goal_loop_on_a_local_model_in_a_throwaway_worktree(tmp_path: Path) -> None:
    run = plan(
        "dogfood", tmp_path, AH_GOAL="add a test", AH_MODEL="local/llmh", AH_MAX_TURNS="3", RUNNER_TEMP=str(tmp_path)
    )
    assert run.returncode == 0, run.stderr
    steps = {s["name"]: s for s in json.loads(run.stdout)}
    assert list(steps) == ["worktree", "deps", "dogfood", "diff", "cleanup"]
    cmd = steps["dogfood"]["cmd"]
    assert cmd[:2] == ["mix", "workshop.goal"]
    assert cmd[cmd.index("--model") + 1] == "local/llmh"
    assert cmd[cmd.index("--workdir") + 1] == str(tmp_path / "ah-dogfood")
    assert steps["cleanup"]["always"] is True


@pytest.mark.parametrize(
    "env",
    [
        {},
        {"AH_GOAL": "x", "AH_MODEL": "openrouter/some-model"},
        {"AH_GOAL": "x", "AH_MODEL": "local/llmh", "AH_MAX_TURNS": "0"},
    ],
)
def test_dogfood_refuses_missing_goal_or_a_remote_model(tmp_path: Path, env: dict[str, str]) -> None:
    run = plan("dogfood", tmp_path, **env)
    assert run.returncode == 2
    assert run.stdout == ""


def test_unknown_job_is_refused(tmp_path: Path) -> None:
    assert plan("deploy", tmp_path).returncode == 2
