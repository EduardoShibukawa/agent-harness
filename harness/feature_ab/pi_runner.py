#!/usr/bin/env python3
"""SPEC-H41/H42: Pi (Nvidia) feature A/B runner.

Reuses runner.py's isolated clone + arm preparation; drives `pi` instead of
opencode. Records the same JSONL row shape where Pi provides the data.
"""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness.feature_ab.runner import (  # noqa: E402
    EVENTS_REL,
    _git,
    _prepare_arm,
    assert_no_leak,
    make_clone,
    read_events,
)
from harness.feature_ab.pi_host import pi_cmd, pi_env, run as pi_run  # noqa: E402


def main() -> int:
    import argparse

    ap = argparse.ArgumentParser(prog="python -m harness.feature_ab.pi_runner")
    ap.add_argument("--task", default="s")
    ap.add_argument("--model", default="nvidia/nemotron-3.5-lightning-30b-a3b")
    ap.add_argument("--repo", type=Path, default=ROOT)
    ap.add_argument("--results", type=Path, default=ROOT / ".storage" / "feature_ab" / "results_pi.jsonl")
    ap.add_argument("--keep", action="store_true")
    args = ap.parse_args()

    task_dir = args.repo / "harness" / "feature_ab" / "tasks" / args.task
    spec = json.loads((task_dir / "task.json").read_text()) if (task_dir / "task.json").is_file() else {}
    prompt = (task_dir / "TASK.md").read_text() if (task_dir / "TASK.md").is_file() else "Fix the bug."
    tmp = Path(tempfile.mkdtemp(prefix="pi_runner_"))
    try:
        clone = make_clone(args.repo, spec.get("pinned_commit", "HEAD"), tmp)
        assert_no_leak(clone)
        _prepare_arm(clone, "deny")
        xdg_tmp = tmp / "xdg"
        xdg_tmp.mkdir(parents=True, exist_ok=True)
        env = pi_env(tmp)
        env["PWD"] = str(clone)
        cmd = pi_cmd(prompt, model=args.model)
        t0 = time.time()
        r = pi_run(cmd, clone, env, int(spec.get("timeout_s", 300)))
        wall = round(time.time() - t0, 2)
        ev_path = clone / EVENTS_REL
        events = read_events(ev_path)
        row = {
            "host": "pi",
            "task": args.task,
            "model": args.model,
            "wall_s": wall,
            "rc": r["rc"],
            "timed_out": r["timed_out"],
            "hook_events": len(events),
            "stdout_head": (r["out"] or "")[:500],
            "stderr_head": (r["err"] or "")[:500],
        }
        args.results.parent.mkdir(parents=True, exist_ok=True)
        with args.results.open("a") as fh:
            fh.write(json.dumps(row) + "\n")
        print(json.dumps(row, indent=2))
    finally:
        if not args.keep:
            shutil.rmtree(tmp, ignore_errors=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
EOF
python -c "import ast; ast.parse(open('harness/feature_ab/pi_runner.py').read()); print('syntax ok')"