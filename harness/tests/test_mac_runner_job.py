"""Contract tests for scripts/mac_runner_job.ts (agent-harness jobs on the Mac runner).

Only the plan is exercised (`--plan` runs nothing); the real run needs the Mac.
"""

import json
import os
import shutil
import subprocess
from pathlib import Path

import jsonschema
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
    assert list(steps) == ["llm-health", "worktree", "deps", "dogfood", "stage", "numstat", "patch", "cleanup"]
    assert steps["llm-health"]["cmd"][-1] == "http://127.0.0.1:8000/v1/models"
    assert all(steps[name]["always"] for name in ("stage", "numstat", "patch", "cleanup"))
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


@pytest.mark.parametrize("base", ["http://192.0.2.10:8000/v1", "https://127.0.0.1:8000/v1", "http://example.com/v1"])
def test_dogfood_refuses_a_non_loopback_llm(tmp_path: Path, base: str) -> None:
    run = plan("dogfood", tmp_path, AH_GOAL="x", AH_MODEL="local/llmh", CAVACO_LOCAL_BASE_URL=base)
    assert run.returncode == 2


def worker_result(tmp_path: Path, **kwargs: object) -> dict:
    args = {
        "taskId": "ah-i001-s01-r1",
        "model": "local/llmh",
        "branch": "spec/ah-i001-s01",
        "goal": None,
        "dogfoodExit": None,
        "numstat": "",
        "linesAfter": {},
        "verify": "",
    }
    args.update(kwargs)
    (tmp_path / "args.json").write_text(json.dumps(args))
    code = (
        f"import {{ buildWorkerResult }} from {json.dumps(str(SCRIPT))};"
        f"const a = JSON.parse(await Bun.file({json.dumps(str(tmp_path / 'args.json'))}).text());"
        "console.log(JSON.stringify(buildWorkerResult(a)))"
    )
    run = subprocess.run(["bun", "-e", code], cwd=ROOT, capture_output=True, text=True, timeout=60)
    assert run.returncode == 0, run.stderr
    result = json.loads(run.stdout)
    schema = json.loads((ROOT / "schemas" / "worker_result.schema.json").read_text())
    jsonschema.validate(result, schema)
    return result


def test_worker_result_of_a_completed_goal_comes_from_measured_data(tmp_path: Path) -> None:
    goal = {"status": "complete", "verify_exit": 0, "metrics": {"turns": 3, "total_tokens": 4200}}
    result = worker_result(
        tmp_path,
        goal=goal,
        dogfoodExit=0,
        numstat="4\t1\tprojects/orchestrator/lib/workshop/agent.ex\n12\t0\tprojects/orchestrator/test/workshop/x_test.exs\n",
        linesAfter={"projects/orchestrator/lib/workshop/agent.ex": 600},
        verify="mix test test/workshop/x_test.exs",
    )
    assert result["status"] == "DONE"
    assert [f["path"] for f in result["files_changed"]] == [
        "projects/orchestrator/lib/workshop/agent.ex",
        "projects/orchestrator/test/workshop/x_test.exs",
    ]
    assert result["files_changed"][0]["lines_after"] == 600
    assert result["tests_added"] == 1
    assert result["commands"][1] == {"cmd": "mix test test/workshop/x_test.exs", "exit_code": 0}
    assert "3 turn(s), 4200 tokens" in result["summary"]
    assert result["blockers"] == []


def test_worker_result_when_the_local_llm_is_down(tmp_path: Path) -> None:
    result = worker_result(tmp_path, llmHealthy=False)
    assert result["status"] == "FAILED"
    assert any("local LLM" in b for b in result["blockers"])


def test_worker_result_of_an_incomplete_goal_is_partial(tmp_path: Path) -> None:
    result = worker_result(tmp_path, goal={"status": "incomplete", "metrics": {"turns": 5}}, dogfoodExit=1)
    assert result["status"] == "PARTIAL"


def test_a_real_run_writes_logs_and_result_without_the_home_path(tmp_path: Path) -> None:
    """main(): runs the steps, keeps going only while they pass, and scrubs $HOME everywhere."""
    home = tmp_path / "home" / "someone"
    home.mkdir(parents=True)
    target = tmp_path / "target"
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    # fake cargo: "builds" an hkit that prints the home directory and exits 0
    (bin_dir / "cargo").write_text(
        "#!/bin/sh\n"
        f"mkdir -p {target}/release\n"
        f"printf '#!/bin/sh\\necho hkit ran in $HOME\\n' > {target}/release/hkit\n"
        f"chmod +x {target}/release/hkit\n"
        "echo built in $HOME\n"
    )
    (bin_dir / "cargo").chmod(0o755)
    env = {k: v for k, v in os.environ.items() if not k.startswith("AH_")}
    env.update(HOME=str(home), PATH=f"{bin_dir}:{env['PATH']}", CARGO_TARGET_DIR=str(target))
    out = tmp_path / "out"
    run = subprocess.run(
        ["bun", str(SCRIPT), "doctor", str(out)], cwd=ROOT, env=env, capture_output=True, text=True, timeout=60
    )
    assert run.returncode == 0, run.stdout + run.stderr
    assert str(home) not in run.stdout
    for name in ("build-hkit.log", "doctor.log", "result.json"):
        text = (out / name).read_text()
        assert str(home) not in text, name
    assert "hkit ran in ~" in (out / "doctor.log").read_text()
    result = json.loads((out / "result.json").read_text())
    assert result["ok"] is True
    assert [s["name"] for s in result["steps"]] == ["build-hkit", "doctor"]
    assert any(line.startswith("AH_MAC_RESULT {") for line in run.stdout.splitlines())


def test_a_failing_step_stops_the_run(tmp_path: Path) -> None:
    bin_dir = tmp_path / "bin"
    bin_dir.mkdir()
    (bin_dir / "cargo").write_text("#!/bin/sh\necho build failed >&2\nexit 101\n")
    (bin_dir / "cargo").chmod(0o755)
    env = {k: v for k, v in os.environ.items() if not k.startswith("AH_")}
    env.update(PATH=f"{bin_dir}:{env['PATH']}", CARGO_TARGET_DIR=str(tmp_path / "t"))
    out = tmp_path / "out"
    run = subprocess.run(
        ["bun", str(SCRIPT), "verify", str(out)], cwd=ROOT, env=env, capture_output=True, text=True, timeout=60
    )
    assert run.returncode == 1
    result = json.loads((out / "result.json").read_text())
    assert result["ok"] is False
    assert [s["name"] for s in result["steps"]] == ["build-hkit"]
    assert result["steps"][0]["exit"] == 101
