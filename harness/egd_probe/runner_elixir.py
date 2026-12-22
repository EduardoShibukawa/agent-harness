#!/usr/bin/env python3
"""EGD probe runner (Elixir agent variant) — uses Workshop.Agent instead of opencode.

Same grading logic as runner.py, but invokes `mix workshop.agent` with the
NVIDIA NIM model via the Elixir built-in agent.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path
from contextlib import ExitStack

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import discovery as _discovery  # noqa: E402
import prompts as _prompts  # noqa: E402
import runner as _runner  # noqa: E402

DISCOVERY_DOMAIN_ENTRY = _discovery.DISCOVERY_DOMAIN_ENTRY
ExpertServer = _discovery.ExpertServer
DISCOVERY_RULE_MAP = _discovery.DISCOVERY_RULE_MAP
ExpertServer = _discovery.ExpertServer
setup_discovery_sandbox = _discovery.setup_discovery_sandbox
APPROACHES = _prompts.APPROACHES
build_prompt = _prompts.build_prompt
_results = _runner._results
_grade = _runner._grade
_make_sandbox = _runner._make_sandbox
_artifact_receipts = _runner._artifact_receipts
DOMAINS = _runner.DOMAINS
DOMAIN_RULE_MAP = _runner.DOMAIN_RULE_MAP

STORAGE = ROOT / ".storage" / "harness" / "egd_probe"
ORCHESTRATOR = ROOT / "projects" / "orchestrator"
NIM_BASE = "https://integrate.api.nvidia.com/v1"


def _resolve_nim_key() -> str:
    key = os.environ.get("NIM_KEY") or os.environ.get("NVIDIA_API_KEY")
    if key:
        return key
    auth_path = Path.home() / ".pi" / "agent" / "auth.json"
    if auth_path.is_file():
        try:
            data = json.loads(auth_path.read_text(encoding="utf-8"))
            entry = data.get("nvidia") or {}
            if isinstance(entry, dict) and entry.get("key"):
                return str(entry["key"])
        except (OSError, json.JSONDecodeError, ValueError):
            pass
    raise RuntimeError(
        "NIM API key not found: set NIM_KEY/NVIDIA_API_KEY or populate ~/.pi/agent/auth.json"
    )


NIM_KEY = _resolve_nim_key()


def _utc() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def _run_agent_elixir(workdir: Path, prompt: str, model: str, timeout: int, extra_env: dict | None = None) -> tuple[dict, float]:
    """Run mix workshop.agent and return (run_record, elapsed)."""
    prompt_path = workdir / "PROMPT.md"
    prompt_path.write_text(prompt, encoding="utf-8")

    env = os.environ.copy()
    env["PWD"] = str(workdir)
    if extra_env:
        env.update(extra_env)
    t0 = time.time()
    try:
        p = subprocess.run(
            [
                "mix",
                "workshop.agent",
                "--workdir",
                str(workdir),
                "--model",
                model,
                "--base",
                NIM_BASE,
                "--key",
                NIM_KEY,
            ],
            capture_output=True,
            text=True,
            timeout=timeout,
            cwd=str(ORCHESTRATOR),
            env=env,
        )
        elapsed = time.time() - t0
    except subprocess.TimeoutExpired:
        return {}, float(timeout)
    except FileNotFoundError:
        return {}, 0.0

    # Read run record
    record_path = workdir / ".storage" / "agent_runs.jsonl"
    record = {}
    if record_path.is_file():
        lines = record_path.read_text(encoding="utf-8").strip().splitlines()
        if lines:
            try:
                record = json.loads(lines[-1])
            except json.JSONDecodeError:
                pass
    return record, elapsed


def run_one(approach: str, domain: str, model: str, timeout: int, keep: bool = False) -> dict:
    _, _, impl, _ = DOMAINS[domain]
    sandbox = _make_sandbox(domain)
    prompt = build_prompt(approach, domain)

    expert_receipts: dict = {}
    if domain == "discovery":
        setup_discovery_sandbox(sandbox)

    # Run agent; for discovery, provide ExpertServer over AF_UNIX.
    if domain == "discovery":
        with ExpertServer() as expert:
            record, elapsed = _run_agent_elixir(
                sandbox, prompt, model, timeout, extra_env={"EXPERT_SOCK": expert.socket_path}
            )
            expert_receipts = expert.receipts()
    else:
        record, elapsed = _run_agent_elixir(sandbox, prompt, model, timeout)

    artifacts = _artifact_receipts(sandbox)
    grade = _grade(sandbox, domain)

    if str(grade.get("error", "")).startswith("no "):
        print(f"[egd_probe_elixir] no impl file in {sandbox}", file=sys.stderr)

    result = {
        "approach": approach,
        "domain": domain,
        "model": model,
        "agent": "elixir",
        "at": _utc(),
        "agent_rc": 0 if record.get("status") == "ok" else 1,
        "wall_sec": round(elapsed, 2),
        "steps": record.get("steps", 0),
        "tokens_input": record.get("input_tokens", 0),
        "tokens_output": record.get("output_tokens", 0),
        "tokens_active": record.get("total_tokens", 0),
        "duration_ms": record.get("duration_ms", 0),
        **artifacts,
        **expert_receipts,
        **grade,
    }
    print(json.dumps(result))
    if keep:
        print(f"[egd_probe_elixir] kept sandbox: {sandbox}", file=sys.stderr)
    else:
        shutil.rmtree(sandbox, ignore_errors=True)
    return result


def main() -> int:
    ap = argparse.ArgumentParser(description="Run EGD probe approaches (Elixir agent)")
    ap.add_argument("--approach", choices=APPROACHES, help="run a single approach (default: all)")
    ap.add_argument("--domain", choices=list(DOMAINS), default="simple", help="domain to run")
    ap.add_argument("--reps", type=int, default=1, help="repetitions per approach")
    ap.add_argument("--model", default="nvidia/nemotron-3.5-lightning-30b-a3b")
    ap.add_argument("--timeout", type=int, default=1800)
    ap.add_argument("--keep", action="store_true", help="keep sandboxes for debugging")
    ap.add_argument("--out", help="result filename in .storage (isolates models)")
    args = ap.parse_args()

    STORAGE.mkdir(parents=True, exist_ok=True)
    results_path = _results(args.domain, args.out)
    prior: list[dict] = []
    if results_path.is_file():
        try:
            prior = json.loads(results_path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, OSError):
            prior = []

    approaches = [args.approach] if args.approach else list(APPROACHES)
    from collections import Counter

    done = Counter(r.get("approach") for r in prior if r.get("agent_rc") == 0)
    all_results = list(prior)
    fresh = []
    for approach in approaches:
        for i in range(done.get(approach, 0), args.reps):
            print(f"[egd_probe_elixir] [{args.domain}] {approach} rep {i + 1}/{args.reps}", file=sys.stderr, flush=True)
            result = run_one(approach, domain=args.domain, model=args.model, timeout=args.timeout, keep=args.keep)
            fresh.append(result)
            all_results.append(result)
            results_path.write_text(json.dumps(all_results, indent=2), encoding="utf-8")
    print(f"[egd_probe_elixir] wrote {len(fresh)} results -> {results_path}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
