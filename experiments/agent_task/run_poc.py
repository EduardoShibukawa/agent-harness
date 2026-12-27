"""Mini POC: agent task with hidden verifier, replicated and thresholded.

Simulates the autoresearch motor without an LLM: applies each candidate patch
to a disposable copy, runs the gate (existing tests) and the bench (hidden
verifier), repeats REPS times, and decides KEEP/REVERT by median gain.
"""
from __future__ import annotations

import json
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]  # harness root
EXP = Path(__file__).resolve().parent
CANDIDATES = sorted((EXP / "candidates").glob("*.patch"))
HIDDEN_TEST = EXP / "hidden_test.py"
REPS = 3
MIN_GAIN = 0.5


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


def run_gate(repo_copy: Path) -> tuple[bool, str]:
    r = subprocess.run(
        ["uv", "run", "--project", str(repo_copy / "data-ml"), "pytest",
         "tests/test_judge_eval.py", "-q"],
        cwd=repo_copy / "data-ml", capture_output=True, text=True, timeout=300,
    )
    return r.returncode == 0, (r.stdout + r.stderr).strip()


def run_bench(repo_copy: Path) -> float:
    dest = repo_copy / "data-ml" / "tests" / "test_hidden_min_accuracy.py"
    shutil.copy(HIDDEN_TEST, dest)
    try:
        r = subprocess.run(
            ["uv", "run", "--project", str(repo_copy / "data-ml"), "pytest",
             "tests/test_hidden_min_accuracy.py", "-q"],
            cwd=repo_copy / "data-ml", capture_output=True, text=True, timeout=300,
        )
        return 1.0 if r.returncode == 0 else 0.0
    finally:
        dest.unlink(missing_ok=True)


def apply_patch(repo_copy: Path, patch: Path) -> tuple[bool, str]:
    r = subprocess.run(
        ["git", "apply", str(patch)],
        cwd=repo_copy, capture_output=True, text=True,
    )
    return r.returncode == 0, r.stderr.strip()


def main() -> int:
    results = []
    for cand in CANDIDATES:
        name = cand.stem
        scores: list[float] = []
        gate_ok_all = True
        t0 = time.monotonic()
        for rep in range(REPS):
            tmp = Path("/tmp") / f"poc_{name}_{rep}"
            _copy_repo(tmp)
            ok, err = apply_patch(tmp, cand)
            if not ok:
                print(f"  {name} rep {rep}: PATCH FAIL: {err}")
                scores.append(0.0)
                gate_ok_all = False
                shutil.rmtree(tmp, ignore_errors=True)
                continue
            gate_ok, gate_out = run_gate(tmp)
            if not gate_ok:
                print(f"  {name} rep {rep}: GATE FAIL")
                scores.append(0.0)
                gate_ok_all = False
                shutil.rmtree(tmp, ignore_errors=True)
                continue
            score = run_bench(tmp)
            scores.append(score)
            print(f"  {name} rep {rep}: score={score}")
            shutil.rmtree(tmp, ignore_errors=True)
        elapsed = time.monotonic() - t0
        median = sorted(scores)[len(scores) // 2]
        decision = "KEEP" if (median >= MIN_GAIN and gate_ok_all) else "REVERT"
        results.append({
            "candidate": name,
            "scores": scores,
            "median": median,
            "gate_ok": gate_ok_all,
            "elapsed_s": round(elapsed, 1),
            "decision": decision,
        })

    print("\n=== RESULTS ===")
    print(f"{'candidate':<28} {'scores':<14} {'median':<8} {'gate':<6} {'decision'}")
    for r in results:
        print(f"{r['candidate']:<28} {str(r['scores']):<14} {r['median']:<8} "
              f"{'OK' if r['gate_ok'] else 'FAIL':<6} {r['decision']}")

    (EXP / "results.json").write_text(json.dumps(results, indent=2) + "\n")
    # write report
    lines = [
        "# Mini POC: agent task with hidden verifier",
        "",
        "## Task",
        "Add `--min-accuracy` to `hkit-judge-eval`: fail (exit 1) when any",
        "dimension's accuracy is below the given threshold.",
        "",
        "## Hidden verifier",
        "Two tests, not shown to the candidate:",
        "- accuracy 0.0 with --min-accuracy 0.9 must exit 1",
        "- accuracy 1.0 with --min-accuracy 0.9 must exit 0",
        "Rubric threshold is 0.0, so only --min-accuracy can fail the verdict.",
        "",
        "## Candidates",
        "| candidate | approach | expected |",
        "|---|---|---|",
        "| 01_correct | adds flag, checks accuracy < min_accuracy | KEEP |",
        "| 02_missing_check | adds flag, never checks it | REVERT |",
        "| 03_wrong_comparison | uses `>` instead of `<` (inverted) | REVERT |",
        "| 04_wrong_flag | uses `--min-acc` instead of `--min-accuracy` | REVERT |",
        "",
        "## Results",
        "",
        "| candidate | scores (3 reps) | median | gate | decision |",
        "|---|---|---|---|---|",
    ]
    for r in results:
        lines.append(
            f"| {r['candidate']} | {r['scores']} | {r['median']} | "
            f"{'OK' if r['gate_ok'] else 'FAIL'} | {r['decision']} |"
        )
    lines += [
        "",
        "## What this proves",
        "- The method (paired, replicated, thresholded) produces a clear KEEP/REVERT",
        "  decision per candidate.",
        "- A wrong implementation is caught by the hidden verifier, not by the gate.",
        "- The gate (existing tests) passes for all candidates that compile; the",
        "  bench (hidden test) is what separates correct from incorrect.",
        "",
        "## What this does not prove",
        "- No LLM was involved. Candidates are hand-written patches, not model",
        "  proposals. Token cost is not measured here.",
        "- The hidden verifier was written by the same person who wrote the task.",
        "  In a real run the verifier is written by a different author.",
        "- N=3 reps with deterministic patches gives zero variance. A real agent",
        "  run would show variance and a real noise floor.",
        "",
        "## The number that matters",
        "Pass/fail of the hidden verifier, not a score in a file. The candidate",
        "that passes the hidden test is KEEP; the rest are REVERT. That is the",
        "metric: verified change or not.",
    ]
    (EXP / "REPORT.md").write_text("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
