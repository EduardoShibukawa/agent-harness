#!/usr/bin/env python3
"""Retry a failed Orca orchestration worker dispatch in place (GOV-002 / GOV-004 recovery).

A worker can stop on a transient model/network error before it commits. This CLI wraps the four
`orca orchestration` calls needed to recover without losing already-correct work:

  1. `worker-stop` the failed dispatch,
  2. snapshot the worktree's uncommitted state (`git status --short`),
  3. `worker-start` a new opencode worker for the *same* task/worktree with `--retry-of` pointing at
     the failed dispatch (optionally on a different model),
  4. `send` a "Resume partial work" note carrying the snapshot, so the new worker reviews git
     status/diff first, keeps what is correct, loops on the oracle, merges the integration branch
     before the final commit, commits and sends worker_done.

The orca binary is resolved from `ORCA_CLI_COMMAND` (falling back to `PATH`). `make test-tooling`
drives this with a fake orca, so no live orchestration server is ever contacted by the tests.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
DEFAULT_MODEL = "cent-ai/hy4-flash-free"
RESUME_SUBJECT = "Resume partial work"
RESUME_BODY_PREFIX = "A previous worker on this worktree stopped (transient model error). Uncommitted state:"


def _orca() -> str:
    return os.environ.get("ORCA_CLI_COMMAND") or shutil.which("orca") or "orca"


def dispatch_id_from_output(stdout: str) -> str | None:
    """Extract the new dispatch id from `worker-start --json` output, tolerating surrounding lines."""
    try:
        data = json.loads(stdout)
        if isinstance(data, dict):
            for key in ("dispatchId", "dispatch_id"):
                if data.get(key):
                    return str(data[key])
    except (json.JSONDecodeError, TypeError):
        pass
    match = re.search(r'"dispatchId"\s*:\s*"([^"]+)"', stdout)
    return match.group(1) if match else None


def git_status(worktree: Path) -> str:
    """One-line `git status --short` snapshot of the worktree, for the resume note."""
    if not worktree.is_dir():
        return "(worktree not found)"
    proc = subprocess.run(
        ["git", "status", "--short"],
        cwd=worktree,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        return f"(git status failed: {proc.stderr.strip()})"
    return " ".join(line.strip() for line in proc.stdout.splitlines() if line.strip()) or "none"


def retry(args: argparse.Namespace) -> int:
    orca = _orca()
    worktree = Path(args.worktree_path) if args.worktree_path else Path(args.workspace_root) / args.worktree

    # 1. Stop the failed dispatch (tolerate failure: it may already be gone).
    subprocess.run(
        [orca, "orchestration", "worker-stop", "--dispatch", args.dispatch, "--json"],
        capture_output=True,
        text=True,
        check=False,
    )

    # 2. Snapshot uncommitted state after the old worker is stopped and before the new one starts.
    state = git_status(worktree)

    # 3. Start a fresh worker on the same task/worktree, linked back to the failed dispatch.
    started = subprocess.run(
        [
            orca,
            "orchestration",
            "worker-start",
            "--json",
            "--task",
            args.task,
            "--retry-of",
            args.dispatch,
            "--worktree",
            f"name:{args.worktree}",
            "--agent",
            "opencode",
            "--model",
            args.model,
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if started.returncode != 0:
        print(
            f"retry failed for {args.worktree}: worker-start exited {started.returncode}: {started.stderr.strip()}",
            file=sys.stderr,
        )
        return 1
    new_id = dispatch_id_from_output(started.stdout)
    if not new_id:
        print(
            f"retry failed for {args.worktree}: no dispatchId in worker-start output: {started.stdout.strip()[:200]}",
            file=sys.stderr,
        )
        return 1

    # 4. Tell the new worker to resume, carrying the snapshot of what the old worker left behind.
    body = (
        f"{RESUME_BODY_PREFIX} {state}. Review git status/diff first, keep what is correct, finish the task, "
        "loop on the oracle until green, merge EduardoShibukawa/w5-integration before the final commit, "
        "then commit and send worker_done."
    )
    sent = subprocess.run(
        [
            orca,
            "orchestration",
            "send",
            "--to",
            f"dispatch:{new_id}",
            "--subject",
            RESUME_SUBJECT,
            "--body",
            body,
            "--json",
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    if sent.returncode != 0:
        print(f"warning: resume note failed to send for {new_id}: {sent.stderr.strip()}", file=sys.stderr)

    print(f"{args.worktree} -> {new_id} (model {args.model}; state: {state})")
    return 0


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(description="Retry a failed Orca opencode worker dispatch in place.")
    parser.add_argument("dispatch", help="the failed dispatch id (passed to --retry-of and worker-stop)")
    parser.add_argument("task", help="the task id to re-dispatch")
    parser.add_argument("worktree", help="the worktree name (passed as --worktree name:<name>)")
    parser.add_argument("--model", default=DEFAULT_MODEL, help=f"model for the new worker (default: {DEFAULT_MODEL})")
    parser.add_argument(
        "--workspace-root",
        default=str(ROOT.parent),
        help="directory holding the named worktrees (default: parent of this checkout)",
    )
    parser.add_argument(
        "--worktree-path", default=None, help="explicit worktree directory (overrides workspace-root/name)"
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    return retry(build_parser().parse_args(argv))


if __name__ == "__main__":
    sys.exit(main())
