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

SCHEMA = Path(__file__).resolve().parents[2] / "schemas" / "run_record.schema.json"
PRICING_PATH = Path(__file__).resolve().parents[2] / "data-ml" / "model_pricing.json"


def _auto_cost(model: str, tokens_in: int, tokens_out: int, cached_tokens: int, reasoning_tokens: int) -> float:
    """Calculate cost from pricing table if model is known."""
    if not PRICING_PATH.is_file() or model in ("none", ""):
        return 0.0
    pricing = json.loads(PRICING_PATH.read_text())
    p = pricing.get("models", {}).get(model)
    if not p:
        return 0.0
    non_cached = max(0, tokens_in - cached_tokens)
    return round(
        non_cached * p["input_per_1m"] / 1e6
        + cached_tokens * p.get("cached_input_per_1m", 0) / 1e6
        + tokens_out * p["output_per_1m"] / 1e6
        + reasoning_tokens * p.get("reasoning_per_1m", p["output_per_1m"]) / 1e6,
        6,
    )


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


def build_record(repo: Path, command: str, attempt: int, provider: str = "none", model: str = "none", tokens_in: int = 0, tokens_out: int = 0, cached_tokens: int = 0, reasoning_tokens: int = 0, usd: float = 0.0, latency_s: float = 0.0) -> dict:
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
        "provider": provider,
        "model": model,
        "started_at": started,
        "finished_at": finished,
        "cost": {
            "tokens_in": tokens_in,
            "tokens_out": tokens_out,
            "cached_tokens": cached_tokens,
            "reasoning_tokens": reasoning_tokens,
            "usd": usd,
            "latency_s": latency_s,
        },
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
    parser.add_argument("--provider", default="none")
    parser.add_argument("--model", default="none")
    parser.add_argument("--tokens-in", type=int, default=0)
    parser.add_argument("--tokens-out", type=int, default=0)
    parser.add_argument("--cached-tokens", type=int, default=0)
    parser.add_argument("--reasoning-tokens", type=int, default=0)
    parser.add_argument("--usd", type=float, default=0.0)
    parser.add_argument("--latency", type=float, default=0.0)
    parser.add_argument("--out", type=Path, default=Path("experiments/run_record/sample.json"))
    args = parser.parse_args()

    repo = args.repo.resolve()
    usd = args.usd
    if usd == 0.0 and args.model not in ("none", "") and (args.tokens_in or args.tokens_out):
        usd = _auto_cost(args.model, args.tokens_in, args.tokens_out, args.cached_tokens, args.reasoning_tokens)
    record = build_record(
        repo, args.acceptance, args.attempt,
        provider=args.provider, model=args.model,
        tokens_in=args.tokens_in, tokens_out=args.tokens_out,
        cached_tokens=args.cached_tokens, reasoning_tokens=args.reasoning_tokens,
        usd=usd, latency_s=args.latency,
    )

    schema = json.loads(SCHEMA.read_text())
    jsonschema.Draft202012Validator(schema).validate(record)

    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(record, indent=2) + "\n")
    print(json.dumps(record, indent=2))
    print(f"\n# validated against {SCHEMA.name}; verdict={record['verdict']}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
