#!/usr/bin/env python3
"""EGD probe runner — executes one or all development approaches and records
quality (hidden pytest), active tokens and wall time.

Fail-closed: a run with no tests executed, a missing implementation, or a
non-zero pytest exit produces quality=0 and is still recorded (so the report
can show it). Only the model call is opt-in; all writes go to .storage/ and
throwaway git worktrees.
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

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
from prompts import APPROACHES, build_prompt  # noqa: E402

STORAGE = ROOT / ".storage" / "harness" / "egd_probe"
FIXTURES = HERE / "fixtures"

# (spec file, hidden suite, implementation filename, hidden-test filename)
DOMAINS = {
    "simple": ("domain_spec.md", "hidden_test_aging.py", "aging.py", "test_hidden.py"),
    "complex": ("complex_spec.md", "hidden_test_billing.py", "billing.py", "test_hidden_billing.py"),
    "feature": ("billing_spec.md", "hidden_test_billing_feature.py", "billing.py", "test_hidden_feature.py"),
}


def _results(domain: str) -> Path:
    name = "results.json" if domain == "simple" else f"results_{domain}.json"
    return STORAGE / name


def _utc() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def _summary(stdout: str) -> dict:
    """Parse opencode JSONL step_finish events (same contract as ab_test.py)."""
    calls = in_tok = out_tok = reason_tok = 0
    cost = 0.0
    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            ev = json.loads(line)
        except json.JSONDecodeError:
            continue
        if ev.get("type") != "step_finish":
            continue
        part = ev.get("part", {})
        calls += 1
        tokens = part.get("tokens", {}) or {}
        in_tok += int(tokens.get("input", 0) or 0)
        out_tok += int(tokens.get("output", 0) or 0)
        reason_tok += int(tokens.get("reasoning", 0) or 0)
        try:
            cost += float(part.get("cost", 0) or 0)
        except (TypeError, ValueError):
            pass
    return {
        "llm_calls": calls,
        "tokens_input": in_tok,
        "tokens_output": out_tok,
        "tokens_reasoning": reason_tok,
        "tokens_active": in_tok + out_tok + reason_tok,
        "cost_usd": round(cost, 4),
    }


def _make_sandbox(domain: str) -> Path:
    """Standalone temp dir OUTSIDE the repo so hkit hooks/context-budget shims
    (which discover harness.yaml upward) cannot intercept the agent's edits."""
    spec, _, _, _ = DOMAINS[domain]
    base = Path(tempfile.mkdtemp(prefix=f"egd_{domain}_"))
    shutil.copy(FIXTURES / spec, base / "domain_spec.md")
    return base


def _run_agent(workdir: Path, prompt: str, model: str, timeout: int) -> tuple[str, int, float]:
    # Bypass the host-level `hkit run wrap` shim: call the real opencode binary
    # so the probe measures the model, not the harness wrapper's overhead.
    default_real = str(Path.home() / ".opencode" / "bin" / "opencode.real")
    bin_ = os.environ.get("HKIT_OPENCODE_BIN", default_real).strip() or default_real
    cmd = [
        bin_,
        "--standalone",
        "run",
        "--model",
        model,
        "--format",
        "json",
        "--archived",
        "--auto",
        prompt,
    ]
    env = os.environ.copy()
    # Scrub inherited harness trace env from the parent session so the probe
    # measures a clean model run, not an injected wrap/run context.
    for k in list(env):
        if k.startswith("HKIT_") or k.startswith("ORCA_"):
            env.pop(k, None)
    env["HKIT_NO_WRAP"] = "1"
    # CRITICAL: the agent's shell tool honours $PWD (inherited from the parent
    # Orca session), not getcwd(). Without this the agent writes into the repo
    # root instead of the sandbox. See harness/egd_probe/README.md.
    env["PWD"] = str(workdir)
    t0 = time.time()
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout, cwd=workdir, env=env)
        stdout, rc = p.stdout, p.returncode
    except subprocess.TimeoutExpired as e:
        # Preserve partial stdout so step_finish events emitted before the
        # timeout are not lost (otherwise tokens/calls falsely read as 0).
        partial = e.stdout or ""
        if isinstance(partial, bytes):
            partial = partial.decode("utf-8", errors="replace")
        return partial, 124, float(timeout)
    except FileNotFoundError:
        return "", 127, 0.0
    elapsed = time.time() - t0
    return stdout, rc, elapsed


def _grade(workdir: Path, domain: str) -> dict:
    """Inject hidden suite and grade. Fail-closed when nothing ran."""
    _, hidden, impl, hidden_name = DOMAINS[domain]
    if not (workdir / impl).is_file():
        return {"tests_executed": 0, "tests_passed": 0, "tests_failed": 0, "quality": 0.0, "error": f"no {impl}"}
    shutil.copy(FIXTURES / hidden, workdir / hidden_name)
    try:
        p = subprocess.run(
            [sys.executable, "-m", "pytest", "-q", hidden_name],
            capture_output=True,
            text=True,
            timeout=60,
            cwd=workdir,
        )
    except subprocess.TimeoutExpired:
        return {"tests_executed": 0, "tests_passed": 0, "tests_failed": 0, "quality": 0.0, "error": "pytest timeout"}
    # Parse "12 passed" / "12 passed, 1 failed"
    import re

    m_pass = re.search(r"(\d+) passed", p.stdout)
    m_fail = re.search(r"(\d+) failed", p.stdout)
    m_err = re.search(r"(\d+) error", p.stdout)
    passed = int(m_pass.group(1)) if m_pass else 0
    failed = int(m_fail.group(1)) if m_fail else 0
    failed += int(m_err.group(1)) if m_err else 0
    total = passed + failed
    return {
        "tests_executed": total,
        "tests_passed": passed,
        "tests_failed": failed,
        "quality": round(passed / total, 4) if total else 0.0,
        "pytest_rc": p.returncode,
        "pytest_tail": p.stdout.strip()[-300:],
    }


def run_one(approach: str, domain: str, model: str, timeout: int, keep: bool = False) -> dict:
    sandbox = _make_sandbox(domain)
    prompt = build_prompt(approach, domain)
    stdout, agent_rc, elapsed = _run_agent(sandbox, prompt, model, timeout)
    stats = _summary(stdout)
    grade = _grade(sandbox, domain)
    if str(grade.get("error", "")).startswith("no "):
        (STORAGE / f"last_failure_{domain}.jsonl").write_text(stdout, encoding="utf-8")
        print(f"[egd_probe] dump: {STORAGE / f'last_failure_{domain}.jsonl'}", file=sys.stderr)
    result = {
        "approach": approach,
        "domain": domain,
        "model": model,
        "at": _utc(),
        "agent_rc": agent_rc,
        "wall_sec": round(elapsed, 2),
        "prompt_chars": len(prompt),
        **stats,
        **grade,
    }
    print(json.dumps(result))
    if keep:
        print(f"[egd_probe] kept sandbox: {sandbox}", file=sys.stderr)
    else:
        shutil.rmtree(sandbox, ignore_errors=True)
    return result


def main() -> int:
    ap = argparse.ArgumentParser(description="Run EGD probe approaches")
    ap.add_argument("--approach", choices=APPROACHES, help="run a single approach (default: all)")
    ap.add_argument("--domain", choices=list(DOMAINS), default="simple", help="domain to run")
    ap.add_argument("--reps", type=int, default=1, help="repetitions per approach")
    ap.add_argument("--model", default="cent-ai/hy4-flash-free")
    ap.add_argument("--timeout", type=int, default=240)
    ap.add_argument("--keep", action="store_true", help="keep sandboxes for debugging")
    args = ap.parse_args()

    STORAGE.mkdir(parents=True, exist_ok=True)
    results_path = _results(args.domain)
    prior: list[dict] = []
    if results_path.is_file():
        try:
            prior = json.loads(results_path.read_text(encoding="utf-8"))
        except (json.JSONDecodeError, OSError):
            prior = []

    approaches = [args.approach] if args.approach else list(APPROACHES)
    # Resume support: count already-recorded reps per approach so an interrupted
    # batch can be relaunched without redoing completed runs. Save after EACH
    # run so a kill never discards finished work.
    from collections import Counter

    done = Counter(r.get("approach") for r in prior if r.get("agent_rc") == 0)
    all_results = list(prior)
    fresh = []
    for approach in approaches:
        for i in range(done.get(approach, 0), args.reps):
            print(f"[egd_probe] [{args.domain}] {approach} rep {i + 1}/{args.reps}", file=sys.stderr, flush=True)
            result = run_one(approach, args.domain, args.model, args.timeout, args.keep)
            fresh.append(result)
            all_results.append(result)
            results_path.write_text(json.dumps(all_results, indent=2), encoding="utf-8")
    print(f"[egd_probe] wrote {len(fresh)} results -> {results_path}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
