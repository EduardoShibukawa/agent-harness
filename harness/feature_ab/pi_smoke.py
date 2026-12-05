#!/usr/bin/env python3
"""Smoke test: run Pi (Nvidia) on one task with hkit, no atlas, no compaction.

Validates that Pi + hkit works end-to-end. Writes a JSONL row with wall time,
exit code, and parsed output. Not a full measurement runner.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--task", default="s")
    ap.add_argument("--model", default="nvidia/nemotron-3.5-lightning-30b-a3b")
    ap.add_argument("--repo", type=Path, default=ROOT)
    ap.add_argument("--results", type=Path, default=Path("/tmp/pi_smoke.jsonl"))
    args = ap.parse_args()

    task_dir = args.repo / "harness" / "feature_ab" / "tasks" / args.task
    prompt = (task_dir / "TASK.md").read_text() if (task_dir / "TASK.md").is_file() else "Fix the bug."
    tmp = Path(tempfile.mkdtemp(prefix="pi_smoke_"))
    clone = args.repo  # use repo directly (no clone) for smoke
    # set all toggleable groups to deny
    cfg = clone / "harness.yaml"
    if cfg.is_file():
        text = cfg.read_text()
        # ensure features block present; if not, append
        if "features:" not in text:
            text += "\nfeatures:\n  context_economy: deny\n  anti_loop: deny\n  completion_proof: deny\n  sdlc_discipline: deny\n  code_quality: deny\n"
        cfg.write_text(text)

    env = dict(os.environ)
    env["HOME"] = str(tmp / "home")
    (tmp / "home").mkdir(parents=True, exist_ok=True)
    # agent dir isolated
    agent_dir = tmp / "pi"
    agent_dir.mkdir(parents=True, exist_ok=True)
    src_auth = Path.home() / ".pi" / "agent" / "auth.json"
    if src_auth.is_file():
        (agent_dir / "auth.json").write_text(src_auth.read_text())
    env["PI_CODING_AGENT_DIR"] = str(agent_dir)
    env["HKIT_BIN"] = str(ROOT / "target" / "debug" / "hkit")
    # install adapter
    ext_dir = clone / ".pi" / "extensions"
    ext_dir.mkdir(parents=True, exist_ok=True)
    (ext_dir / "hkit.ts").write_text((ROOT / "adapters" / "pi_extension.ts").read_text())

    cmd = ["pi", "--provider", "nvidia", "--model", args.model, "--print", "--no-session", prompt]
    t0 = time.time()
    r = subprocess.run(cmd, cwd=clone, env=env, capture_output=True, text=True, timeout=300)
    wall = round(time.time() - t0, 2)

    row = {
        "host": "pi",
        "model": args.model,
        "task": args.task,
        "wall_s": wall,
        "rc": r.returncode,
        "stdout_head": r.stdout[:500],
        "stderr_head": r.stderr[:500],
    }
    args.results.parent.mkdir(parents=True, exist_ok=True)
    with args.results.open("a") as fh:
        fh.write(json.dumps(row) + "\n")
    print(json.dumps(row, indent=2))
    # cleanup
    import shutil

    shutil.rmtree(tmp, ignore_errors=True)
    return 0 if r.returncode == 0 else 1


if __name__ == "__main__":
    raise SystemExit(main())
