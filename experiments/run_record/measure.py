"""Mini POC for H0: produce one valid run_record from a real local run.

Usage:
  python3 experiments/run_record/measure.py --repo . --acceptance "cargo fmt --all -- --check"
"""
from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import time
from datetime import UTC, datetime
from pathlib import Path

import jsonschema

SCHEMA = Path(__file__).with_name("schema.json")


def sha256_text(text: str) -> str:
    return hashlib.sha256(text.encode("utf-8")).hexdigest()


def sha256_file(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def git_sha(repo: Path) -> str:
    out = subprocess.run(
        ["git", "-C", str(repo), "rev-parse", "HEAD"],
        capture_output=True, text=True, check=True,
    ).stdout.strip()
    return out


def run_acceptance(repo: Path, command: str) -> tuple[int, str, float]:
    started = time.monotonic()
    done = subprocess.run(
        command, shell=True, cwd=repo, capture_output=True, text=True, check=False,
    )
    elapsed = time.monotonic() - started
    combined = (done.stdout or "") + (done.stderr or "")
    return done.returncode, combined, elapsed


def build_record(repo: Path, command: str, attempt: int) -> dict:
    sha = git_sha(repo)
    started = datetime.now(UTC).isoformat(timespec="seconds").replace("+00:00", "Z")
    code, output, elapsed = run_acceptance(repo, command)
    finished = datetime.now(UTC).isoformat(timespec="seconds").replace("+00:00", "Z")
    # collect a couple of real artifacts so the field is exercised
    artifacts = []
    for rel in ("Cargo.toml", "AGENTS.md"):
        p = repo / rel
        if p.is_file():
            artifacts.append({"path": rel, "sha256": sha256_file(p)})
    return {
        "schema_version": "run_record/1",
        "record_id": f"run-{sha[:12]}-{attempt}",
        "repo": str(repo.resolve().name),
        "sha": sha,
        "workflow": "local",
        "attempt": attempt,
        "agent": "hkit",
        "model": "none",
        "started_at": started,
        "finished_at": finished,
        "cost": {"tokens_in": 0, "tokens_out": 0, "usd": 0.0},
        "acceptance": {
            "command": command,
            "exit_code": code,
            "sha256": sha256_text(output),
        },
        "verdict": "pass" if code == 0 else "fail",
        "artifacts": artifacts,
        "parent_record_id": None,
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--repo", type=Path, default=Path("."))
    parser.add_argument("--acceptance", default="cargo fmt --all -- --check")
    parser.add_argument("--attempt", type=int, default=1)
    parser.add_argument("--out", type=Path, default=Path("experiments/run_record/sample.json"))
    args = parser.parse_args()

    repo = args.repo.resolve()
    record = build_record(repo, args.acceptance, args.attempt)

    schema = json.loads(SCHEMA.read_text())
    jsonschema.Draft202012Validator(schema).validate(record)

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(record, indent=2))
    print(f"\n# validated against {SCHEMA.name}; verdict={record['verdict']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
