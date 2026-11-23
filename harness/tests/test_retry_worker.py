"""Offline contract tests for `harness/scripts/retry_worker.py`.

A fake `orca` binary (via `ORCA_CLI_COMMAND`) captures the four orchestration calls, so these tests
never contact a live orchestration server. They assert the stop -> snapshot -> start -> send sequence
and the resume note contents.
"""

from __future__ import annotations

import importlib.util
import json
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "harness" / "scripts" / "retry_worker.py"


def _write_fake_orca(tmp_path: Path) -> tuple[Path, Path]:
    """Write a fake `orca` that logs each call as JSON lines and returns a new dispatch id."""
    binary = tmp_path / "fake-orca"
    log = tmp_path / "orca-calls.jsonl"
    binary.write_text(
        "#!/usr/bin/env python3\n"
        "import json, os, sys\n"
        f"LOG = {str(log)!r}\n"
        "with open(LOG, 'a') as f:\n"
        "    f.write(json.dumps(sys.argv[1:]) + '\\n')\n"
        "args = sys.argv[1:]\n"
        "if 'worker-start' in args:\n"
        "    print(json.dumps({'dispatchId': 'new-dispatch-42'}))\n"
        "sys.exit(0)\n",
        encoding="utf-8",
    )
    binary.chmod(0o755)
    return binary, log


def _run(tmp_path: Path, *args: str, env_extra: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    env["ORCA_CLI_COMMAND"] = str(tmp_path / "fake-orca")
    if env_extra:
        env.update(env_extra)
    return subprocess.run(
        [sys.executable, str(SCRIPT), "old-dispatch-1", "task-9", "wt-alpha", *args],
        capture_output=True,
        text=True,
        env=env,
    )


def test_dispatch_id_from_output_handles_json_and_noise() -> None:
    spec = importlib.util.spec_from_file_location("retry", SCRIPT)
    assert spec is not None and spec.loader is not None
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    assert mod.dispatch_id_from_output('{"dispatchId":"abc"}') == "abc"
    assert mod.dispatch_id_from_output('log line\n{"dispatchId":"xyz"}\n') == "xyz"
    assert mod.dispatch_id_from_output('prefix "dispatchId":"q" suffix') == "q"
    assert mod.dispatch_id_from_output("nothing here") is None


def test_retry_calls_stop_start_send_in_order(tmp_path: Path) -> None:
    binary, log = _write_fake_orca(tmp_path)
    proc = _run(tmp_path, "--worktree-path", str(tmp_path))
    assert proc.returncode == 0, proc.stderr
    calls = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()]
    assert [c[1] for c in calls] == ["worker-stop", "worker-start", "send"]

    stop, start, send = calls
    assert stop[0:2] == ["orchestration", "worker-stop"]
    assert "--dispatch" in stop and stop[stop.index("--dispatch") + 1] == "old-dispatch-1"

    assert start[0:2] == ["orchestration", "worker-start"]
    assert start[start.index("--retry-of") + 1] == "old-dispatch-1"
    assert start[start.index("--worktree") + 1] == "name:wt-alpha"
    assert start[start.index("--agent") + 1] == "opencode"
    assert start[start.index("--model") + 1] == "cent-ai/hy4-flash-free"

    assert send[0:2] == ["orchestration", "send"]
    assert send[send.index("--to") + 1] == "dispatch:new-dispatch-42"
    body = send[send.index("--body") + 1]
    assert "Review git status/diff first" in body
    assert "w5-integration" in body
    assert "worker_done" in body


def test_retry_respects_model_override_and_reports_state(tmp_path: Path) -> None:
    _write_fake_orca(tmp_path)
    proc = _run(tmp_path, "--model", "antigravity/gemini", "--worktree-path", str(tmp_path))
    assert proc.returncode == 0, proc.stderr
    assert "wt-alpha -> new-dispatch-42" in proc.stdout
    assert "antigravity/gemini" in proc.stdout


def test_summary_from_output_forwards_to_resume_note(tmp_path: Path) -> None:
    """A non-clean worktree snapshot is captured verbatim in the resume note sent to the new worker."""
    binary, log = _write_fake_orca(tmp_path)
    worktree = tmp_path / "wt"
    worktree.mkdir()
    subprocess.run(["git", "init", "-q"], cwd=worktree, check=True)
    (worktree / "scratch.txt").write_text("uncommitted", encoding="utf-8")
    proc = _run(tmp_path, "--worktree-path", str(worktree))
    assert proc.returncode == 0, proc.stderr
    assert "?? scratch.txt" in proc.stdout
    calls = [json.loads(line) for line in log.read_text(encoding="utf-8").splitlines()]
    send = calls[2]
    body = send[send.index("--body") + 1]
    assert "?? scratch.txt" in body


def test_missing_worktree_does_not_crash(tmp_path: Path) -> None:
    _write_fake_orca(tmp_path)
    proc = _run(tmp_path, "--worktree-path", str(tmp_path / "does-not-exist"))
    assert proc.returncode == 0, proc.stderr
    assert "worktree not found" in proc.stdout


def test_worker_start_failure_exits_nonzero(tmp_path: Path) -> None:
    binary, _log = _write_fake_orca(tmp_path)
    binary.write_text(
        "#!/usr/bin/env python3\n"
        "import sys\n"
        "if 'worker-start' in sys.argv:\n"
        "    sys.stderr.write('server down')\n"
        "    sys.exit(2)\n"
        "sys.exit(0)\n",
        encoding="utf-8",
    )
    binary.chmod(0o755)
    proc = _run(tmp_path, "--worktree-path", str(tmp_path))
    assert proc.returncode == 1
    assert "no dispatchId" not in proc.stderr
    assert "worker-start exited 2" in proc.stderr
