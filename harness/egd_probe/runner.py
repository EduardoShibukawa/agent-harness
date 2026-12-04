#!/usr/bin/env python3
"""EGD probe runner — executes one or all development approaches and records
quality (hidden pytest), active tokens and wall time.

Fail-closed: a run with no tests executed, a missing implementation, or a
non-zero pytest exit produces quality=0 and is still recorded (so the report
can show it). Only the model call is opt-in; all writes go to .storage/ and
throwaway temp dirs.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
from discovery import (  # noqa: E402
    DISCOVERY_DOMAIN_ENTRY,
    DISCOVERY_RULE_MAP,
    ExpertServer,
    setup_discovery_sandbox,
)
from prompts import APPROACHES, build_prompt  # noqa: E402

STORAGE = ROOT / ".storage" / "harness" / "egd_probe"
FIXTURES = HERE / "fixtures"

# (spec file, hidden suite, implementation filename, hidden-test filename)
DOMAINS = {
    "simple": ("domain_spec.md", "hidden_test_aging.py", "aging.py", "test_hidden.py"),
    "complex": ("complex_spec.md", "hidden_test_billing.py", "billing.py", "test_hidden_billing.py"),
    "feature": ("billing_spec.md", "hidden_test_billing_feature.py", "billing.py", "test_hidden_feature.py"),
    "discovery": DISCOVERY_DOMAIN_ENTRY,
}

DOMAIN_RULE_MAP: dict[str, tuple[tuple[str, str], ...]] = {
    "feature": (
        ("test_next_date_", "anchor_recurrence"),
        ("test_unknown_coupon", "coupons"),
        ("test_coupon_", "coupons"),
        ("test_stateful_renew", "late_fee_idempotency"),
        ("test_unknown_subscription", "late_fee_idempotency"),
        ("test_proration_", "proration"),
        ("test_composition", "composition"),
        ("test_yearly_", "yearly_recurrence"),
        ("test_worked_sequence", "worked_sequence"),
    ),
    "discovery": tuple(DISCOVERY_RULE_MAP.items()),
}

_WRITE_TOOLS = frozenset({"write", "edit", "apply_patch", "create_file"})
_SHELL_TOOLS = frozenset({"shell", "bash"})


def _results(domain: str, out: str | None = None) -> Path:
    """Results path. `--out` isolates concurrent model runs (the resume counter
    is per-file, so two models must never share one file)."""
    if out:
        return STORAGE / out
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


def _tool_exit_code(state: dict) -> int:
    meta = state.get("metadata")
    meta = meta if isinstance(meta, dict) else {}
    inner = meta.get("metadata")
    inner = inner if isinstance(inner, dict) else {}
    raw = inner.get("exit")
    if raw is None:
        raw = meta.get("exit")
    if raw is None:
        return 1 if state.get("status") == "error" else 0
    try:
        return int(raw)
    except (TypeError, ValueError):
        return 1 if state.get("status") == "error" else 0


def _process_receipts(stdout: str, impl: str) -> dict:
    """Parse opencode JSONL tool_use events into process-fidelity receipts."""
    tool_calls = 0
    test_files: set[str] = set()
    first_test_idx: int | None = None
    first_impl_idx: int | None = None
    first_expert_idx: int | None = None
    expert_calls = 0
    pytest_runs: list[tuple[int, int]] = []

    for line in stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            ev = json.loads(line)
        except json.JSONDecodeError:
            continue
        if not isinstance(ev, dict) or ev.get("type") != "tool_use":
            continue
        idx = tool_calls
        tool_calls += 1
        part = ev.get("part")
        part = part if isinstance(part, dict) else {}
        tool = part.get("tool")
        state = part.get("state")
        state = state if isinstance(state, dict) else {}
        inp = state.get("input")
        inp = inp if isinstance(inp, dict) else {}

        if tool in _WRITE_TOOLS:
            raw_path = str(inp.get("path") or inp.get("filePath") or inp.get("file_path") or "")
            if raw_path:
                name = Path(raw_path).name
                if name == impl:
                    if first_impl_idx is None:
                        first_impl_idx = idx
                elif name.startswith("test_") or name.endswith(".feature") or "test_" in raw_path:
                    test_files.add(name)
                    if first_test_idx is None:
                        first_test_idx = idx
        elif tool in _SHELL_TOOLS:
            cmd = str(inp.get("command", "") or "")
            if "pytest" in cmd:
                pytest_runs.append((idx, _tool_exit_code(state)))
            if "ask_expert.py" in cmd:
                expert_calls += 1
                if first_expert_idx is None:
                    first_expert_idx = idx

    first_red = next((i for i, rc in pytest_runs if rc != 0), None)
    return {
        "tool_calls": tool_calls,
        "test_files_written": sorted(test_files),
        "test_before_impl": first_test_idx is not None and (first_impl_idx is None or first_test_idx < first_impl_idx),
        "saw_red": any(rc != 0 for _, rc in pytest_runs),
        "red_before_green": first_red is not None and any(rc == 0 and i > first_red for i, rc in pytest_runs),
        "final_local_pytest_pass": bool(pytest_runs) and pytest_runs[-1][1] == 0,
        "ask_expert_calls": expert_calls,
        "ask_expert_before_impl": first_expert_idx is not None
        and (first_impl_idx is None or first_expert_idx < first_impl_idx),
    }


def _artifact_receipts(workdir: Path) -> dict:
    """Inspect sandbox test/feature files on disk before grading."""
    feature_files = sorted(workdir.glob("*.feature"))
    scenarios = 0
    for fpath in feature_files:
        text = fpath.read_text(encoding="utf-8", errors="replace")
        scenarios += sum(1 for ln in text.splitlines() if ln.lstrip().startswith(("Scenario:", "Scenario Outline:")))

    test_files = sorted(workdir.glob("test_*.py"))
    test_lines = 0
    gherkin_bound = False
    for tpath in test_files:
        body = tpath.read_text(encoding="utf-8", errors="replace")
        test_lines += sum(1 for ln in body.splitlines() if ln.strip())
        if feature_files and (".feature" in body or "pytest_bdd" in body):
            gherkin_bound = True
    return {
        "feature_scenarios": scenarios,
        "gherkin_bound": gherkin_bound,
        "local_test_lines": test_lines,
    }


def _make_sandbox(domain: str) -> Path:
    """Standalone temp dir OUTSIDE the repo so hkit hooks/context-budget shims
    (which discover harness.yaml upward) cannot intercept the agent's edits."""
    spec, _, _, _ = DOMAINS[domain]
    base = Path(tempfile.mkdtemp(prefix=f"egd_{domain}_"))
    shutil.copy(FIXTURES / spec, base / "domain_spec.md")
    return base


def _run_agent(
    workdir: Path,
    prompt: str,
    model: str,
    timeout: int,
    extra_env: dict[str, str] | None = None,
) -> tuple[str, int, float]:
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
    if extra_env:
        env.update(extra_env)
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


def _rule_for_test(domain: str, tc_name: str) -> str | None:
    for prefix, rule in DOMAIN_RULE_MAP.get(domain, ()):
        if tc_name.startswith(prefix):
            return rule
    return None


def _parse_junit_xml(xml_path: Path, domain: str) -> dict | None:
    if not xml_path.is_file():
        return None
    try:
        root = ET.parse(xml_path).getroot()
    except (ET.ParseError, OSError):
        return None

    suites = [root] if root.tag == "testsuite" else list(root.findall("testsuite"))
    if not suites:
        return None

    tests = sum(int(s.attrib.get("tests", 0) or 0) for s in suites)
    failures = sum(int(s.attrib.get("failures", 0) or 0) for s in suites)
    errors = sum(int(s.attrib.get("errors", 0) or 0) for s in suites)
    skipped = sum(int(s.attrib.get("skipped", 0) or 0) for s in suites)
    testcases = [tc for s in suites for tc in s.findall("testcase")]

    executed = max(0, tests - skipped)
    passed = max(0, executed - failures - errors)
    failed = failures + errors

    all_errored = errors > 0 and (not testcases or all(tc.find("error") is not None for tc in testcases))
    collection_error = (errors > 0 and (all_errored or executed == 0)) or (passed == 0 and errors > 0 and failures == 0)
    if collection_error and passed == 0 and failures == 0:
        executed = 0

    quality = round(passed / executed, 4) if executed else 0.0
    out: dict = {
        "tests_executed": executed,
        "tests_passed": passed,
        "tests_failed": failed,
        "quality": quality,
        "collection_error": collection_error,
    }

    rules_spec = DOMAIN_RULE_MAP.get(domain)
    if rules_spec:
        rules_ordered = list(dict.fromkeys(r for _, r in rules_spec))
        rule_pass = {r: 0 for r in rules_ordered}
        rule_total = {r: 0 for r in rules_ordered}
        if executed > 0:
            for tc in testcases:
                if tc.find("skipped") is not None:
                    continue
                rule = _rule_for_test(domain, tc.attrib.get("name", ""))
                if rule is None:
                    continue
                rule_total[rule] += 1
                if tc.find("failure") is None and tc.find("error") is None:
                    rule_pass[rule] += 1
        rule_scores = {r: round(rule_pass[r] / rule_total[r], 4) if rule_total[r] else 0.0 for r in rules_ordered}
        out["rule_scores"] = rule_scores
        out["rule_quality"] = round(sum(rule_scores.values()) / len(rule_scores), 4) if executed else 0.0
        out["all_rules_pass"] = bool(
            executed > 0 and all(rule_total[r] > 0 and rule_pass[r] == rule_total[r] for r in rules_ordered)
        )
    else:
        out["rule_quality"] = quality
        out["all_rules_pass"] = bool(executed > 0 and failed == 0)
    return out


def _parse_pytest_stdout(stdout: str) -> dict:
    m_pass = re.search(r"(\d+) passed", stdout)
    m_fail = re.search(r"(\d+) failed", stdout)
    m_err = re.search(r"(\d+) error", stdout)
    passed = int(m_pass.group(1)) if m_pass else 0
    failures = int(m_fail.group(1)) if m_fail else 0
    errors = int(m_err.group(1)) if m_err else 0
    failed = failures + errors
    collection_error = passed == 0 and errors > 0 and failures == 0
    executed = 0 if collection_error else passed + failed
    quality = round(passed / executed, 4) if executed else 0.0
    return {
        "tests_executed": executed,
        "tests_passed": passed,
        "tests_failed": failed,
        "quality": quality,
        "collection_error": collection_error,
        "rule_quality": quality,
        "all_rules_pass": bool(executed > 0 and failed == 0),
    }


def _grade(workdir: Path, domain: str) -> dict:
    """Inject hidden suite and grade via JUnitXML. Fail-closed when nothing ran."""
    _, hidden, impl, hidden_name = DOMAINS[domain]
    if not (workdir / impl).is_file():
        return {
            "tests_executed": 0,
            "tests_passed": 0,
            "tests_failed": 0,
            "quality": 0.0,
            "rule_quality": 0.0,
            "all_rules_pass": False,
            "collection_error": False,
            "error": f"no {impl}",
        }
    shutil.copy(FIXTURES / hidden, workdir / hidden_name)
    fd, xml_raw = tempfile.mkstemp(prefix="egd_junit_", suffix=".xml")
    os.close(fd)
    xml_path = Path(xml_raw)
    try:
        try:
            p = subprocess.run(
                [
                    sys.executable,
                    "-m",
                    "pytest",
                    "--noconftest",
                    "-o",
                    "cache_dir=/tmp/egd_pytest_cache",
                    f"--junitxml={xml_path}",
                    "-q",
                    hidden_name,
                ],
                capture_output=True,
                text=True,
                timeout=60,
                cwd=workdir,
            )
        except subprocess.TimeoutExpired:
            return {
                "tests_executed": 0,
                "tests_passed": 0,
                "tests_failed": 0,
                "quality": 0.0,
                "rule_quality": 0.0,
                "all_rules_pass": False,
                "collection_error": False,
                "error": "pytest timeout",
            }
        parsed = _parse_junit_xml(xml_path, domain) or _parse_pytest_stdout(p.stdout)
        return {
            **parsed,
            "pytest_rc": p.returncode,
            "pytest_tail": p.stdout.strip()[-300:],
        }
    finally:
        xml_path.unlink(missing_ok=True)


def run_one(approach: str, domain: str, model: str, timeout: int, keep: bool = False) -> dict:
    _, _, impl, _ = DOMAINS[domain]
    sandbox = _make_sandbox(domain)
    prompt = build_prompt(approach, domain)
    expert_receipts: dict = {}
    if domain == "discovery":
        setup_discovery_sandbox(sandbox)
        with ExpertServer() as expert:
            stdout, agent_rc, elapsed = _run_agent(
                sandbox, prompt, model, timeout, extra_env={"EXPERT_SOCK": expert.socket_path}
            )
            expert_receipts = expert.receipts()
    else:
        stdout, agent_rc, elapsed = _run_agent(sandbox, prompt, model, timeout)
    stats = _summary(stdout)
    receipts = _process_receipts(stdout, impl)
    artifacts = _artifact_receipts(sandbox)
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
        **receipts,
        **artifacts,
        **expert_receipts,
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
    ap.add_argument("--out", help="result filename in .storage (isolates models; e.g. results_feature_hy4.json)")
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
