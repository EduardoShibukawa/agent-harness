#!/usr/bin/env python3
"""A/B test orchestration for self-improvement loop.

Runs candidate vs baseline using hkit run start/end, collects metrics
via eval pipeline, and returns comparison results.
"""

from __future__ import annotations

import json
import os
import subprocess
import sys
import time
from dataclasses import asdict, dataclass
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

# Add project root to path
ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))

# Find hkit binary (prefer local build; HKIT_BIN selects it for tests)
HKIT_BIN = Path(os.environ.get("HKIT_BIN", str(ROOT / "target" / "release" / "hkit")))
if not HKIT_BIN.is_file() and "HKIT_BIN" not in os.environ:
    HKIT_BIN = Path("hkit")  # fallback to PATH

from harness.eval import EvalPipeline, RunMetrics


@dataclass
class ABTestResult:
    """Result of an A/B test comparing candidate vs baseline."""

    candidate_id: str
    baseline_metrics: RunMetrics | None
    candidate_metrics: RunMetrics | None
    tasks_tested: list[str]
    promotion_decision: Any | None = None
    completed_at: str | None = None
    error: str | None = None


# Sample tasks for A/B testing (can be extended via .hkit/ab_tasks.txt or golden/*/task.txt)
DEFAULT_SAMPLE_TASKS = [
    "Inspect harness.yaml and CLAUDE.md and summarize active invariants and verification commands without editing files.",
    "Inspect crates/hkit-core/src/lib.rs and verify public module structure without modifying files.",
    "Check adapters/ and list the registered host adapter files without modifying files.",
    "Inspect .storage/slop-baseline.json if present and report the current ratchet metrics without editing files.",
    "Read roles.json and summarize role-to-pool mappings cleanly without modifying files.",
]


def resolve_sample_tasks(repo_root: Path | None = None, golden_dir: Path | None = None) -> list[str]:
    """Resolve repo-grounded sample tasks before falling back to DEFAULT_SAMPLE_TASKS."""
    base = repo_root or Path.cwd()
    custom = base / ".hkit" / "ab_tasks.txt"
    if custom.is_file():
        lines = [ln.strip() for ln in custom.read_text(encoding="utf-8").splitlines() if ln.strip() and not ln.strip().startswith("#")]
        if lines:
            return lines
    if golden_dir and golden_dir.is_dir():
        tasks = [
            p.read_text(encoding="utf-8").strip()
            for p in sorted(golden_dir.glob("*/task.txt"))
            if p.read_text(encoding="utf-8").strip()
        ]
        if tasks:
            return tasks
    return list(DEFAULT_SAMPLE_TASKS)


def run_hkit_start(
    spec: str,
    agent: str,
    model: str,
    worktree: str,
    runs_dir: Path,
    budget_cents: int = 0,
    dispatch_id: str = "",
) -> tuple[str, Path, dict[str, Any]] | tuple[None, None, None]:
    """Run `hkit run start` and return ``(run_id, run_dir, meta)``.

    The run directory is discovered from the ``output=`` line printed by hkit
    (``run_id=... trace_id=... output=...``). A generated id is used only as a
    fallback for older hkit binaries. The root span's ``meta.json`` is loaded
    so its trace headers can be injected into the agent child process.
    """
    fallback_id = f"run_{int(time.time())}_{os.getpid()}"
    fallback_dir = runs_dir / fallback_id

    cmd = [
        str(HKIT_BIN),
        "run",
        "start",
        "--spec",
        spec,
        "--agent",
        agent,
        "--model",
        model,
        "--worktree",
        worktree,
        "--budget-cents",
        str(budget_cents),
        "--output",
        str(fallback_dir),
    ]
    if dispatch_id:
        cmd.extend(["--dispatch-id", dispatch_id])

    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        if result.returncode != 0:
            print(f"[ab_test] hkit run start failed: {result.stderr}", file=sys.stderr)
            return None, None, None
    except subprocess.TimeoutExpired:
        print("[ab_test] hkit run start timed out", file=sys.stderr)
        return None, None, None
    except FileNotFoundError:
        print("[ab_test] hkit not found in PATH", file=sys.stderr)
        return None, None, None

    output = _parse_run_output(result.stdout)
    run_id = output.get("run_id") or fallback_id
    run_dir = Path(output["output"]) if output.get("output") else fallback_dir
    return run_id, run_dir, _load_run_meta(run_dir)


def _parse_run_output(stdout: str) -> dict[str, str]:
    """Parse ``run_id=... trace_id=... output=...`` from hkit run start stdout."""
    parsed: dict[str, str] = {}
    for token in stdout.split():
        if "=" not in token:
            continue
        key, _, value = token.partition("=")
        if key in {"run_id", "trace_id", "output"}:
            parsed[key] = value.strip()
    return parsed


def _load_run_meta(run_dir: Path) -> dict[str, Any]:
    """Load ``meta.json`` written by ``hkit run start`` (best effort)."""
    meta_path = run_dir / "meta.json"
    try:
        with meta_path.open(encoding="utf-8") as f:
            data = json.load(f)
        return data if isinstance(data, dict) else {}
    except (OSError, json.JSONDecodeError):
        return {}


def _trace_env_from_meta(
    run_id: str,
    worktree: str,
    agent: str,
    meta: dict[str, Any],
    run_dir: Path | None = None,
) -> dict[str, str]:
    """Build the W3C trace env to inject into the agent child process.

    ``HKIT_OTEL_JSONL`` is derived from the run directory (``<run_dir>/
    trace.otlp.json``), mirroring the host shim's ``seedTraceEnv()``. The real
    ``meta.json`` written by ``hkit run start`` does not carry this path, so
    deriving it here is what lets the adapter append to the root trace.
    """
    otel_jsonl = str(meta.get("otel_jsonl", ""))
    if not otel_jsonl and run_dir is not None:
        otel_jsonl = str(run_dir / "trace.otlp.json")
    return {
        "TRACEPARENT": str(meta.get("traceparent", "")),
        "TRACESTATE": str(meta.get("tracestate", "")),
        "HKIT_OTEL_JSONL": otel_jsonl,
        "ORCA_RUN_ID": str(meta.get("run_id", run_id)),
        "ORCA_WORKSPACE_ID": str(meta.get("worktree", worktree)),
        "ORCA_AGENT": str(meta.get("agent", agent)),
        "HKIT_NO_WRAP": "1",
    }


def _extract_opencode_tokens(stdout: str) -> tuple[int, int, int]:
    """Extract (llm_calls, input_tokens, output_tokens) from opencode JSONL stdout."""
    calls = 0
    in_tok = 0
    out_tok = 0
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
        calls += 1
        tokens = ev.get("part", {}).get("tokens", {})
        if isinstance(tokens, dict):
            in_tok += int(tokens.get("input", 0) or 0)
            out_tok += int(tokens.get("output", 0) or 0)
    return calls, in_tok, out_tok


def _run_agent_with_stats(
    spec: str,
    model: str,
    worktree: str,
    agent: str,
    timeout_sec: int,
    trace_env: dict[str, str],
) -> tuple[bool, int, int, int]:
    """Run the agent and return ``(ok, llm_calls, input_tokens, output_tokens)``."""
    opencode_bin = os.environ.get("HKIT_OPENCODE_BIN", "opencode").strip() or "opencode"
    cmd = [
        opencode_bin,
        "run",
        "--model",
        model,
        "--format",
        "json",
        "--archived",
        "--auto",
        spec,
    ]
    env = os.environ.copy()
    env.update({k: v for k, v in trace_env.items() if v})
    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_sec, env=env)
    except subprocess.TimeoutExpired:
        print(f"[ab_test] agent timed out after {timeout_sec}s", file=sys.stderr)
        return False, 0, 0, 0
    except FileNotFoundError:
        print(f"[ab_test] agent not found in PATH: {opencode_bin}", file=sys.stderr)
        return False, 0, 0, 0
    if result.returncode != 0:
        print(f"[ab_test] agent failed (exit {result.returncode}): {result.stderr[:200]}", file=sys.stderr)
        return False, 0, 0, 0
    calls, in_tok, out_tok = _extract_opencode_tokens(result.stdout)
    return True, calls, in_tok, out_tok


def _run_agent(
    spec: str,
    model: str,
    worktree: str,
    agent: str,
    timeout_sec: int,
    trace_env: dict[str, str],
) -> bool:
    """Invoke the configured agent (opencode) on the task spec."""
    ok, _, _, _ = _run_agent_with_stats(spec, model, worktree, agent, timeout_sec, trace_env)
    return ok


def _verify_run(receipt_repo: str | None) -> bool:
    """Fail-closed verification before closing the run."""
    cmd = [str(HKIT_BIN), "verify", "--diff", "--ratchet", "--layer", "all"]
    if receipt_repo:
        cmd.extend(["--repo", receipt_repo])
    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
    except (subprocess.TimeoutExpired, FileNotFoundError):
        return False
    return result.returncode == 0


def run_hkit_end(
    run_id: str,
    runs_dir: Path,
    receipt_repo: str | None = None,
    single_slot_max_gb: float = 24.0,
) -> dict[str, Any] | None:
    """Run `hkit run end` and return the verdict JSON."""
    cmd = [
        str(HKIT_BIN),
        "run",
        "end",
        "--run-id",
        run_id,
        "--runs-root",
        str(runs_dir),
        "--no-resource-profile",
    ]
    if receipt_repo:
        cmd.extend(["--receipt-repo", receipt_repo])
    cmd.extend(["--single-slot-max-gb", str(single_slot_max_gb)])

    try:
        result = subprocess.run(cmd, capture_output=True, text=True, timeout=120)
        if result.returncode not in (0, 1):  # 0=PASS, 1=FAIL (both valid)
            print(f"[ab_test] hkit run end error (exit {result.returncode}): {result.stderr}", file=sys.stderr)
            return None
    except subprocess.TimeoutExpired:
        print("[ab_test] hkit run end timed out", file=sys.stderr)
        return None
    except FileNotFoundError:
        print("[ab_test] hkit not found in PATH", file=sys.stderr)
        return None

    # Parse verdict from stdout (JSON)
    try:
        verdict = json.loads(result.stdout.strip())
        return verdict
    except json.JSONDecodeError:
        print(f"[ab_test] Failed to parse verdict JSON: {result.stdout[:200]}", file=sys.stderr)
        return None


def wait_for_agent_completion(
    run_id: str,
    runs_dir: Path,
    timeout_sec: int = 300,
    poll_interval_sec: int = 5,
) -> bool:
    """Wait for the agent to complete by polling for verdict.json or timeout."""
    run_dir = runs_dir / run_id
    verdict_path = run_dir / "verdict.json"
    trace_path = run_dir / "trace.otlp.json"

    start_time = time.time()
    while time.time() - start_time < timeout_sec:
        if verdict_path.is_file() and trace_path.is_file():
            # Check if trace has content (not just root span)
            try:
                with trace_path.open() as f:
                    trace = json.load(f)
                spans = trace.get("resourceSpans", [])
                if spans and len(spans[0].get("scopeSpans", [])) > 0:
                    span_count = len(spans[0]["scopeSpans"][0].get("spans", []))
                    if span_count > 1:  # More than just root span
                        return True
            except Exception:
                pass
        time.sleep(poll_interval_sec)

    print(f"[ab_test] Timeout waiting for run {run_id} to complete", file=sys.stderr)
    return False


def run_single_task(
    spec: str,
    agent: str,
    model: str,
    worktree: str,
    runs_dir: Path,
    timeout_sec: int = 300,
    receipt_repo: str | None = None,
) -> RunMetrics | None:
    """Run one task end-to-end and return ``RunMetrics`` (or ``None``).

    Flow: ``hkit run start`` → agent (with injected trace headers) →
    fail-closed ``hkit verify --diff`` → ``hkit run end`` → eval pipeline.

    The agent's ``output``, run directory and ``meta.json`` are produced by
    ``hkit run start``; ``run_dir`` is discovered from its stdout so a real
    hkit binary that picks its own id/dir is handled correctly.
    """
    run_id, run_dir, meta = run_hkit_start(spec, agent, model, worktree, runs_dir)
    if not run_id or run_dir is None:
        return None

    print(f"[ab_test] Started run {run_id} in {run_dir} for spec: {spec[:50]}...")

    effective_repo = receipt_repo or str(Path.cwd())
    trace_env = _trace_env_from_meta(run_id, worktree, agent, meta, run_dir)
    ok, calls, in_tok, out_tok = _run_agent_with_stats(spec, model, worktree, agent, timeout_sec, trace_env)
    if not ok:
        print(f"[ab_test] Agent failed for run {run_id}; closing run with failure", file=sys.stderr)

    if not _verify_run(effective_repo):
        print(f"[ab_test] Verification FAILED for run {run_id}; refusing to promote", file=sys.stderr)
        return None

    verdict = run_hkit_end(run_id, runs_dir, effective_repo)
    if not verdict:
        return None

    pipeline = EvalPipeline(runs_dir=runs_dir)
    metrics = pipeline.extract_metrics(run_id)
    if metrics is not None and metrics.tokens_total == 0 and (in_tok + out_tok) > 0:
        metrics.tokens_input = in_tok
        metrics.tokens_output = out_tok
        metrics.tokens_total = in_tok + out_tok
        metrics.llm_calls = max(metrics.llm_calls, calls)
    return metrics


def run_ab_test(
    candidate: Any,
    baseline_metrics: list[RunMetrics],
    sample_tasks_count: int = 5,
    runs_dir: Path = ROOT / ".storage" / "harness" / "runs",
    golden_dir: Path = ROOT / "harness" / "golden",
    max_parallel: int = 3,
    timeout_sec: int = 300,
    model: str = "cent-ai/hy4-flash-free",
    agent: str = "opencode",
    worktree: str = "alti-mvp1",
    receipt_repo: str | None = None,
) -> ABTestResult:
    """Run A/B test: candidate vs baseline on sample tasks.

    Args:
        candidate: Candidate object with id, type, changes
        baseline_metrics: List of baseline RunMetrics
        sample_tasks_count: Number of tasks to test
        runs_dir: Directory for hkit runs
        golden_dir: Golden traces directory
        max_parallel: Max parallel runs (respects single-slot gate)
        timeout_sec: Timeout per run
        model: Model for candidate runs
        agent: Agent to use (opencode, pi, dsh)
        worktree: Worktree name
        receipt_repo: Receipt repo for verification

    Returns:
        ABTestResult with baseline and candidate metrics
    """
    # Select sample tasks grounded to the repository
    tasks = resolve_sample_tasks(golden_dir=golden_dir)[:sample_tasks_count]

    # Compute aggregate baseline from provided metrics or use golden
    if baseline_metrics:
        # Average baseline metrics
        baseline_agg = average_metrics(baseline_metrics)
    else:
        # Use golden trace as baseline
        baseline_agg = create_golden_baseline(golden_dir)

    # Apply candidate changes to create modified spec/config
    candidate_spec_modifier = build_spec_modifier(candidate)

    candidate_metrics_list = []

    # Run candidate on each task (sequential for now to respect single-slot)
    for i, task in enumerate(tasks):
        modified_spec = candidate_spec_modifier(task)
        print(f"[ab_test] Running candidate task {i + 1}/{len(tasks)}: {task[:50]}...")

        metrics = run_single_task(
            spec=modified_spec,
            agent=agent,
            model=model,
            worktree=worktree,
            runs_dir=runs_dir,
            timeout_sec=timeout_sec,
            receipt_repo=receipt_repo,
        )

        if metrics:
            candidate_metrics_list.append(metrics)
            print(f"[ab_test] Task {i + 1} completed: status={metrics.status}, tokens={metrics.tokens_total}")
        else:
            print(f"[ab_test] Task {i + 1} failed to produce metrics")

    # Aggregate candidate metrics
    candidate_agg = average_metrics(candidate_metrics_list) if candidate_metrics_list else None

    result = ABTestResult(
        candidate_id=candidate.id,
        baseline_metrics=baseline_agg,
        candidate_metrics=candidate_agg,
        tasks_tested=tasks,
        completed_at=datetime.now(timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z"),
    )

    return result


def average_metrics(metrics_list: list[RunMetrics]) -> RunMetrics | None:
    """Average a list of RunMetrics into a single aggregate."""
    if not metrics_list:
        return None

    n = len(metrics_list)
    # Use first as base for non-numeric fields
    base = metrics_list[0]

    return RunMetrics(
        run_id=f"avg_{base.run_id}",
        trace_id=base.trace_id,
        status="PASS" if all(m.status in {"PASS", "SUCCESS", "OK", "COMPLETED"} for m in metrics_list) else "MIXED",
        duration_ms=int(sum(m.duration_ms for m in metrics_list) / n),
        tool_calls_total=int(sum(m.tool_calls_total for m in metrics_list) / n),
        tool_calls_failed=int(sum(m.tool_calls_failed for m in metrics_list) / n),
        tool_call_success_rate=sum(m.tool_call_success_rate for m in metrics_list) / n,
        hook_allows=int(sum(m.hook_allows for m in metrics_list) / n),
        hook_denies=int(sum(m.hook_denies for m in metrics_list) / n),
        deny_rate=sum(m.deny_rate for m in metrics_list) / n,
        llm_calls=int(sum(m.llm_calls for m in metrics_list) / n),
        tokens_input=int(sum(m.tokens_input for m in metrics_list) / n),
        tokens_output=int(sum(m.tokens_output for m in metrics_list) / n),
        tokens_total=int(sum(m.tokens_total for m in metrics_list) / n),
        token_efficiency=sum(m.token_efficiency for m in metrics_list) / n,
        latency_p50_ms=sum(m.latency_p50_ms for m in metrics_list) / n,
        latency_p95_ms=sum(m.latency_p95_ms for m in metrics_list) / n,
        latency_p99_ms=sum(m.latency_p99_ms for m in metrics_list) / n,
        cost_cents=int(sum(m.cost_cents for m in metrics_list) / n),
        cpu_avg_percent=sum(m.cpu_avg_percent or 0 for m in metrics_list) / n,
        memory_peak_gb=sum(m.memory_peak_gb or 0 for m in metrics_list) / n,
        gpu_peak_gb=sum(m.gpu_peak_gb or 0 for m in metrics_list) / n,
        single_slot_valid=all(m.single_slot_valid for m in metrics_list),
        started_at=base.started_at,
        ended_at=base.ended_at,
    )


def create_golden_baseline(golden_dir: Path) -> RunMetrics | None:
    """Create a baseline RunMetrics from golden trace expected_metrics.json."""
    for golden_path in golden_dir.iterdir():
        if golden_path.is_dir():
            expected_path = golden_path / "expected_metrics.json"
            if expected_path.is_file():
                with expected_path.open() as f:
                    expected = json.load(f)

                return RunMetrics(
                    run_id=f"golden_{golden_path.name}",
                    trace_id="golden",
                    status=expected.get("status", "PASS"),
                    duration_ms=0,
                    tool_calls_total=expected.get("tool_calls_total", 0),
                    tool_calls_failed=0,
                    tool_call_success_rate=1.0,
                    hook_allows=0,
                    hook_denies=expected.get("hook_denies", 0),
                    deny_rate=0.0,
                    llm_calls=expected.get("llm_calls", 0),
                    tokens_input=expected.get("tokens_input", 0),
                    tokens_output=expected.get("tokens_output", 0),
                    tokens_total=expected.get("tokens_input", 0) + expected.get("tokens_output", 0),
                    token_efficiency=expected.get("tokens_output", 0) / max(1, expected.get("tool_calls_total", 1)),
                    latency_p50_ms=expected.get("latency_p50_ms", 0),
                    latency_p95_ms=expected.get("latency_p95_ms", 0),
                    latency_p99_ms=0.0,
                    cost_cents=expected.get("cost_cents", 0),
                    cpu_avg_percent=None,
                    memory_peak_gb=None,
                    gpu_peak_gb=None,
                    single_slot_valid=expected.get("single_slot_valid", True),
                    started_at="",
                    ended_at="",
                )
    return None


def build_spec_modifier(candidate: Any) -> callable:
    """Build a function that modifies a task spec based on candidate changes."""
    changes = candidate.changes if hasattr(candidate, "changes") else candidate.get("changes", {})
    cand_type = candidate.type if hasattr(candidate, "type") else candidate.get("type", "prompt")

    def modifier(base_spec: str) -> str:
        if cand_type == "prompt":
            # Prepend prompt additions to spec
            additions = []
            if "system_prompt_additions" in changes:
                additions.append(changes["system_prompt_additions"])
            if "tool_instructions" in changes:
                additions.append(f"TOOL INSTRUCTIONS: {changes['tool_instructions']}")
            if "few_shot_examples" in changes:
                for ex in changes["few_shot_examples"]:
                    additions.append(f"Example: {ex}")

            if additions:
                return "\n\n".join(additions) + "\n\n" + base_spec

        elif cand_type == "config":
            # Config changes don't modify spec directly (would need env vars or config file)
            # For now, pass through
            pass

        elif cand_type == "strategy":
            # Strategy changes could add constraints to spec
            strategy_notes = []
            if "max_tool_calls_per_turn" in changes:
                strategy_notes.append(f"Limit tool calls per turn to {changes['max_tool_calls_per_turn']}")
            if "context_window_limit" in changes:
                strategy_notes.append(f"Keep context under {changes['context_window_limit']} tokens")

            if strategy_notes:
                return "STRATEGY CONSTRAINTS:\n" + "\n".join(strategy_notes) + "\n\n" + base_spec

        return base_spec

    return modifier


def save_ab_test_result(result: ABTestResult, output_path: Path) -> None:
    """Save A/B test result to JSON file."""
    output_path.parent.mkdir(parents=True, exist_ok=True)
    data = {
        "candidate_id": result.candidate_id,
        "baseline_metrics": asdict(result.baseline_metrics) if result.baseline_metrics else None,
        "candidate_metrics": asdict(result.candidate_metrics) if result.candidate_metrics else None,
        "tasks_tested": result.tasks_tested,
        "promotion_decision": asdict(result.promotion_decision) if result.promotion_decision else None,
        "completed_at": result.completed_at,
        "error": result.error,
    }
    with output_path.open("w", encoding="utf-8") as f:
        json.dump(data, f, indent=2)


def main() -> int:
    import argparse

    parser = argparse.ArgumentParser(description="Run A/B test for candidate")
    parser.add_argument("--candidate", type=Path, required=True, help="Candidate JSON file")
    parser.add_argument("--baseline-metrics", type=Path, help="Baseline metrics JSON file")
    parser.add_argument("--sample-tasks", type=int, default=5, help="Number of sample tasks")
    parser.add_argument("--runs-dir", type=Path, default=ROOT / ".storage" / "harness" / "runs")
    parser.add_argument("--golden-dir", type=Path, default=ROOT / "harness" / "golden")
    parser.add_argument("--max-parallel", type=int, default=3)
    parser.add_argument("--timeout", type=int, default=300)
    parser.add_argument("--model", default="cent-ai/hy4-flash-free")
    parser.add_argument("--agent", default="opencode")
    parser.add_argument("--worktree", default="alti-mvp1")
    parser.add_argument("--receipt-repo", type=str, help="Receipt repo for verification")
    parser.add_argument("--output", type=Path, help="Write result to this path")
    args = parser.parse_args()

    with args.candidate.open(encoding="utf-8") as f:
        candidate_data = json.load(f)

    # Simple candidate object
    class Candidate:
        def __init__(self, data):
            self.__dict__.update(data)

    candidate = Candidate(candidate_data)

    baseline_metrics = []
    if args.baseline_metrics and args.baseline_metrics.is_file():
        with args.baseline_metrics.open(encoding="utf-8") as f:
            data = json.load(f)
            # Could be single or list
            if isinstance(data, list):
                baseline_metrics = [RunMetrics(**m) for m in data]
            else:
                baseline_metrics = [RunMetrics(**data)]

    result = run_ab_test(
        candidate=candidate,
        baseline_metrics=baseline_metrics,
        sample_tasks_count=args.sample_tasks,
        runs_dir=args.runs_dir,
        golden_dir=args.golden_dir,
        max_parallel=args.max_parallel,
        timeout_sec=args.timeout,
        model=args.model,
        agent=args.agent,
        worktree=args.worktree,
        receipt_repo=args.receipt_repo,
    )

    if args.output:
        save_ab_test_result(result, args.output)
        print(f"Wrote A/B test result to {args.output}")
    else:
        print(
            json.dumps(
                {
                    "candidate_id": result.candidate_id,
                    "baseline": asdict(result.baseline_metrics) if result.baseline_metrics else None,
                    "candidate": asdict(result.candidate_metrics) if result.candidate_metrics else None,
                    "tasks_tested": result.tasks_tested,
                },
                indent=2,
            )
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
