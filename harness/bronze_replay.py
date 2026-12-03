"""SPEC-H43 AC-5: replay recorded Bash commands through ``hkit hook pre``.

Every ``part.state.input.command`` string in ``<runs-dir>/*/stdout.jsonl`` is fed to a
``PreToolUse`` Bash payload in a throwaway cwd holding only ``harness.yaml``, so the replay
never writes the worktree's ``.storage/`` and carries no loop-guard state between commands.
A Bronze deny is exit 2 with ``HG-BRONZE-READONLY`` in stdout or stderr.
"""

from __future__ import annotations

import argparse
import json
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

RULE = "HG-BRONZE-READONLY"
MINIMAL = "version: 1\nproject_name: bronze-replay\nstacks: [rust]\n"


def _command(event: object) -> str | None:
    part = event.get("part") if isinstance(event, dict) else None
    state = part.get("state") if isinstance(part, dict) else None
    data = state.get("input") if isinstance(state, dict) else None
    cmd = data.get("command") if isinstance(data, dict) else None
    return cmd if isinstance(cmd, str) and cmd else None


def commands(stream: Path) -> list[str]:
    """Every Bash command recorded in one run's ``stdout.jsonl``."""
    out: list[str] = []
    for line in stream.read_text(errors="replace").splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        cmd = _command(event)
        if cmd is not None:
            out.append(cmd)
    return out


def runs(runs_dir: Path) -> dict[str, list[str]]:
    """Run name -> its commands, in stable order."""
    return {p.parent.name: commands(p) for p in sorted(runs_dir.glob("*/stdout.jsonl"))}


class Isolated:
    """A temp cwd holding only ``harness.yaml``; one fresh session id per command."""

    def __init__(self) -> None:
        self.root = Path(tempfile.mkdtemp(prefix="bronze-replay-"))
        src = Path("harness.yaml")
        text = src.read_text() if src.is_file() else MINIMAL
        (self.root / "harness.yaml").write_text(text)
        self.count = 0

    def __enter__(self) -> "Isolated":
        return self

    def __exit__(self, *_exc: object) -> None:
        shutil.rmtree(self.root, ignore_errors=True)

    def deny(self, binary: str, cmd: str) -> bool:
        self.count += 1
        payload = {
            "hook_event_name": "PreToolUse",
            "session_id": f"replay-{self.count}",
            "cwd": str(self.root),
            "tool_name": "Bash",
            "tool_input": {"command": cmd},
        }
        done = subprocess.run(
            [binary, "hook", "pre", "--host", "claude", "--require-harness-yaml"],
            input=json.dumps(payload),
            capture_output=True,
            text=True,
            cwd=str(self.root),
        )
        blob = (done.stdout or "") + (done.stderr or "")
        return done.returncode == 2 and RULE in blob


def verdicts(binary: str, tree: dict[str, list[str]]) -> dict[tuple[str, int], bool]:
    """(run, index) -> denied, for every command of every run."""
    out: dict[tuple[str, int], bool] = {}
    with Isolated() as iso:
        for name, cmds in tree.items():
            for index, cmd in enumerate(cmds):
                out[(name, index)] = iso.deny(binary, cmd)
    return out


def summarize(binary: str, tree: dict[str, list[str]], seen: dict[tuple[str, int], bool]) -> dict:
    before = {key for key, denied in seen.items() if denied}
    after = verdicts(binary, tree)
    changed = [
        {
            "run": run,
            "command": tree[run][index],
            "before": "deny" if before_deny else "allow",
            "after": "deny" if after[(run, index)] else "allow",
        }
        for (run, index), before_deny in sorted(seen.items())
        if after[(run, index)] != before_deny
    ]
    new = [c for c in changed if c["before"] == "allow" and c["after"] == "deny"]
    per_run = {run: sum(1 for (r, _), d in after.items() if r == run and d) for run in tree}
    return {
        "runs": per_run,
        "before": len(before),
        "after": sum(per_run.values()),
        "changed": changed,
        "new_denies": new,
    }


def report(data: dict) -> None:
    print(f"before: {data['before']} {RULE} denies")
    if data["after"] is not None:
        print(f"after:  {data['after']} {RULE} denies")
    for item in data["changed"]:
        print(f"  {item['before']} -> {item['after']}  [{item['run']}] {item['command'][:120]}")
    print(f"new denies: {len(data['new_denies'])}")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs-dir", required=True, type=Path)
    parser.add_argument("--hkit", required=True, help="binary replayed as 'before'")
    parser.add_argument("--hkit-after", help="binary replayed as 'after' (default: none)")
    parser.add_argument("--json", action="store_true")
    args = parser.parse_args(argv)

    tree = runs(args.runs_dir)
    if not tree:
        print(f"no */stdout.jsonl under {args.runs_dir}", file=sys.stderr)
        return 2
    total = sum(len(cmds) for cmds in tree.values())
    before = verdicts(args.hkit, tree)
    base = {
        "runs": {run: sum(1 for (r, _), d in before.items() if r == run and d) for run in tree},
        "before": sum(before.values()),
        "after": None,
        "changed": [],
        "new_denies": [],
    }
    data = {**base, **summarize(args.hkit_after, tree, before)} if args.hkit_after else base
    data["commands"] = total
    data["runs_total"] = len(tree)
    if args.json:
        print(json.dumps(data, indent=2))
    else:
        print(f"{len(tree)} runs, {total} commands")
        report(data)
    return 1 if data["new_denies"] else 0


if __name__ == "__main__":
    raise SystemExit(main())
