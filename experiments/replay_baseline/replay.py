"""Mini POC: replay a baseline run_record against a modified harness.

Reads a baseline record (task + expected verdict), re-executes the task
on a disposable copy without the fix (baseline) and with the fix (after),
and compares verdicts. This is the "effect metric" (field 3): did the
harness change actually fix the problem?
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
EXP = Path(__file__).resolve().parent
BASELINE_RECORD = EXP / "baseline_record.json"
HIDDEN_TEST = REPO / "experiments" / "agent_task" / "hidden_test.py"
PATCH = REPO / "experiments" / "agent_task" / "candidates" / "01_candidate.patch"


def _copy_repo(tmp: Path) -> None:
    if tmp.exists():
        shutil.rmtree(tmp)
    shutil.copytree(
        REPO, tmp,
        ignore=shutil.ignore_patterns(
            ".git", ".venv", "__pycache__", "*.pyc", ".storage",
            "experiments", "node_modules",
        ),
    )
    subprocess.run(["git", "init", "-q"], cwd=tmp, check=True)
    subprocess.run(["git", "add", "-A"], cwd=tmp, check=True)
    subprocess.run(["git", "commit", "-q", "-m", "base"], cwd=tmp, check=True)


def _run_hidden(tmp: Path) -> tuple[float, str]:
    dest = tmp / "data-ml" / "tests" / "test_hidden_min_accuracy.py"
    shutil.copy(HIDDEN_TEST, dest)
    try:
        r = subprocess.run(
            ["uv", "run", "--project", str(tmp / "data-ml"), "pytest",
             "tests/test_hidden_min_accuracy.py", "-q"],
            cwd=tmp / "data-ml", capture_output=True, text=True, timeout=300,
        )
        return (1.0 if r.returncode == 0 else 0.0), (r.stdout + r.stderr).strip()[-500:]
    finally:
        dest.unlink(missing_ok=True)


def main() -> int:
    record = json.loads(BASELINE_RECORD.read_text())
    print(f"Baseline record: {record['record_id']}")
    print(f"Task: {record['task']}")
    print(f"Baseline verdict: {record['verdict']} ({record['verdict_reason']})")
    print()

    # Step 1: re-execute on baseline (no fix)
    print("Step 1: re-executing on baseline (no fix)...")
    tmp_before = Path("/tmp/replay_before")
    _copy_repo(tmp_before)
    score_before, out_before = _run_hidden(tmp_before)
    verdict_before = "pass" if score_before == 1.0 else "fail"
    print(f"  verdict: {verdict_before} (score={score_before})")
    shutil.rmtree(tmp_before, ignore_errors=True)

    # Step 2: re-execute with fix applied
    print("Step 2: re-executing with fix applied...")
    tmp_after = Path("/tmp/replay_after")
    _copy_repo(tmp_after)
    r = subprocess.run(
        ["git", "apply", str(PATCH)],
        cwd=tmp_after, capture_output=True, text=True,
    )
    if r.returncode != 0:
        print(f"  PATCH FAIL: {r.stderr}")
        return 1
    score_after, out_after = _run_hidden(tmp_after)
    verdict_after = "pass" if score_after == 1.0 else "fail"
    print(f"  verdict: {verdict_after} (score={score_after})")
    shutil.rmtree(tmp_after, ignore_errors=True)

    # Step 3: compare
    print()
    print("=== COMPARISON ===")
    print(f"  baseline record verdict: {record['verdict']}")
    print(f"  re-executed (before):   {verdict_before}")
    print(f"  re-executed (after):    {verdict_after}")
    print()

    improved = (verdict_before == "fail" and verdict_after == "pass")
    if improved:
        print("RESULT: IMPROVED. The harness change fixed the problem.")
        print("The baseline record's task now passes after the fix.")
    elif verdict_before == verdict_after:
        print("RESULT: NO CHANGE. The fix did not alter the outcome.")
    else:
        print("RESULT: REGRESSED. The fix made things worse.")
    print()

    # write after record
    after_record = {
        "schema_version": record["schema_version"],
        "record_id": record["record_id"].replace("baseline", "after"),
        "repo": record["repo"],
        "sha": "after-fix",
        "workflow": record["workflow"],
        "attempt": 1,
        "task": record["task"],
        "command": record["command"],
        "verdict": verdict_after,
        "verdict_reason": "hidden verifier passes" if verdict_after == "pass" else "hidden verifier fails",
        "cost_tokens": None,
        "cost_usd": None,
        "parent_record_id": record["record_id"],
        "notes": f"Re-executed from baseline {record['record_id']}. Before: {verdict_before}. After: {verdict_after}.",
    }
    (EXP / "after_record.json").write_text(json.dumps(after_record, indent=2) + "\n")
    print(f"Written: {EXP / 'after_record.json'}")

    # write report
    lines = [
        "# Mini POC: replay baseline",
        "",
        "## Concept",
        "A baseline run_record captures a task + verdict at a given SHA.",
        "Re-executing the same task after a harness change and comparing",
        "verdicts proves whether the change actually fixed the problem.",
        "This is the effect metric (field 3): not 'did tests pass' but",
        "'did the defect disappear from the traces'.",
        "",
        "## Baseline record",
        f"- record_id: {record['record_id']}",
        f"- verdict: {record['verdict']}",
        f"- reason: {record['verdict_reason']}",
        "",
        "## Re-execution",
        f"- Before (no fix): {verdict_before} (score={score_before})",
        f"- After (with fix): {verdict_after} (score={score_after})",
        "",
        "## Conclusion",
        "IMPROVED" if improved else ("NO CHANGE" if verdict_before == verdict_after else "REGRESSED"),
        "",
        "## What this proves",
        "- A run_record can serve as a golden input (task + context).",
        "- Re-executing the same task after a change and comparing verdicts",
        "  gives a concrete effect metric.",
        "- parent_record_id links the before/after for traceability.",
        "",
        "## What this does not prove",
        "- The baseline record is hand-written, not captured from a real run.",
        "- Cost (tokens) is not measured (no LLM involved).",
        "- Only one task is replayed. A real benchmark needs N canonical tasks.",
        "- True replay (deterministic) is impossible; this is re-execution.",
    ]
    (EXP / "REPORT.md").write_text("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
PY