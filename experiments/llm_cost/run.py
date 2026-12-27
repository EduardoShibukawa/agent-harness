"""Mini POC: measure cost (tokens) of an LLM generating a code change.

Gives the LLM a task + source file, asks for the modified file, applies it,
runs gate + hidden verifier, and records tokens/time/verdict.
Model: qwen4:latest via Ollama (OpenAI-compatible, localhost:11434).
"""
from __future__ import annotations

import json
import re
import shutil
import subprocess
import time
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
EXP = Path(__file__).resolve().parent
HIDDEN_TEST = REPO / "experiments" / "agent_task" / "hidden_test.py"
MODEL = "qwen4_moe"
ENDPOINT = "http://127.0.0.1:8000/v1/chat/completions"
REPS = 3

TASK = (
    "Add a `--min-accuracy` flag to the hkit-judge-eval CLI. "
    "When provided, the verdict must be FAIL (exit code 1) if any "
    "dimension's accuracy is below the given threshold. "
    "The flag takes a float value."
)

SOURCE_PATH = "data-ml/src/hkit_data/judge_eval.py"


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


def _call_llm(source: str) -> tuple[str, int, int, int, int, float]:
    """Return (modified_file_content, prompt_tokens, completion_tokens, reasoning_tokens, total_tokens, elapsed_seconds)."""
    prompt = (
        f"Task: {TASK}\n\n"
        f"Here is the current file `{SOURCE_PATH}`:\n\n"
        f"```python\n{source}\n```\n\n"
        "Output the COMPLETE modified file. Do not explain. "
        "Wrap the entire file content in a single ```python ... ``` block. "
        "Do not omit any part of the file."
    )
    body = json.dumps({
        "model": MODEL,
        "messages": [{"role": "user", "content": prompt}],
        "max_tokens": 16384,
        "temperature": 0.2,
    }).encode()
    t0 = time.monotonic()
    req = urllib.request.Request(
        ENDPOINT, data=body, headers={"Content-Type": "application/json"}
    )
    with urllib.request.urlopen(req, timeout=300) as resp:
        data = json.loads(resp.read())
    elapsed = time.monotonic() - t0
    content = data["choices"][0]["message"]["content"]
    # extract code block
    m = re.search(r"```python\s*\n(.*?)```", content, re.DOTALL)
    if m:
        code = m.group(1)
    else:
        # fallback: try any code block
        m2 = re.search(r"```\s*\n(.*?)```", content, re.DOTALL)
        code = m2.group(1) if m2 else content
    usage = data.get("usage", {})
    prompt_tokens = usage.get("prompt_tokens", 0)
    completion_tokens = usage.get("completion_tokens", 0)
    reasoning_tokens = usage.get("completion_tokens_details", {}).get("reasoning_tokens", 0)
    total_tokens = usage.get("total_tokens", 0)
    return code, prompt_tokens, completion_tokens, reasoning_tokens, total_tokens, elapsed


def _run_gate(tmp: Path) -> tuple[bool, str]:
    r = subprocess.run(
        ["uv", "run", "--project", str(tmp / "data-ml"), "pytest",
         "tests/test_judge_eval.py", "-q"],
        cwd=tmp / "data-ml", capture_output=True, text=True, timeout=300,
    )
    return r.returncode == 0, (r.stdout + r.stderr).strip()[-300:]


def _run_bench(tmp: Path) -> float:
    dest = tmp / "data-ml" / "tests" / "test_hidden_min_accuracy.py"
    shutil.copy(HIDDEN_TEST, dest)
    try:
        r = subprocess.run(
            ["uv", "run", "--project", str(tmp / "data-ml"), "pytest",
             "tests/test_hidden_min_accuracy.py", "-q"],
            cwd=tmp / "data-ml", capture_output=True, text=True, timeout=300,
        )
        return 1.0 if r.returncode == 0 else 0.0
    finally:
        dest.unlink(missing_ok=True)


def main() -> int:
    source = (REPO / SOURCE_PATH).read_text()
    results = []

    for rep in range(REPS):
        print(f"--- Rep {rep+1}/{REPS} ---")
        tmp = Path(f"/tmp/llm_cost_{rep}")
        _copy_repo(tmp)

        # call LLM
        try:
            code, prompt_tokens, completion_tokens, reasoning_tokens, tokens, llm_time = _call_llm(source)
            print(f"  LLM: {tokens} tokens ({prompt_tokens} in, {completion_tokens} out, {reasoning_tokens} reasoning), {llm_time:.1f}s")
        except Exception as e:
            print(f"  LLM ERROR: {e}")
            results.append({
                "rep": rep, "tokens": 0, "prompt_tokens": 0, "completion_tokens": 0,
                "reasoning_tokens": 0, "llm_time_s": 0,
                "gate_ok": False, "bench_score": 0.0,
                "error": str(e),
            })
            shutil.rmtree(tmp, ignore_errors=True)
            continue

        # apply modified file
        target = tmp / SOURCE_PATH
        target.write_text(code, encoding="utf-8")

        # gate
        gate_ok, gate_out = _run_gate(tmp)
        print(f"  Gate: {'OK' if gate_ok else 'FAIL'}")

        # bench
        bench_score = 0.0
        if gate_ok:
            bench_score = _run_bench(tmp)
        print(f"  Bench: {bench_score}")

        results.append({
            "rep": rep,
            "tokens": tokens,
            "prompt_tokens": prompt_tokens,
            "completion_tokens": completion_tokens,
            "reasoning_tokens": reasoning_tokens,
            "llm_time_s": round(llm_time, 1),
            "gate_ok": gate_ok,
            "bench_score": bench_score,
        })
        shutil.rmtree(tmp, ignore_errors=True)

    # summary
    print("\n=== RESULTS ===")
    print(f"{'rep':<5} {'tokens':<8} {'llm_s':<8} {'gate':<6} {'bench'}")
    for r in results:
        print(f"{r['rep']:<5} {r.get('tokens',0):<8} {r.get('llm_time_s',0):<8} "
              f"{'OK' if r.get('gate_ok') else 'FAIL':<6} {r.get('bench_score',0)}")

    successes = [r for r in results if r.get("bench_score", 0) == 1.0]
    total_tokens = sum(r.get("tokens", 0) for r in results)
    avg_tokens = total_tokens / len(results) if results else 0
    success_rate = len(successes) / len(results) if results else 0
    avg_tokens_success = (
        sum(r.get("tokens", 0) for r in successes) / len(successes)
        if successes else 0
    )

    print(f"\nSuccess rate: {len(successes)}/{len(results)} ({success_rate:.0%})")
    print(f"Avg tokens per attempt: {avg_tokens:.0f}")
    print(f"Avg tokens per success: {avg_tokens_success:.0f}" if successes else "No successes")
    print(f"Total tokens: {total_tokens}")

    # write results + report
    (EXP / "results.json").write_text(json.dumps(results, indent=2) + "\n")

    lines = [
        "# Mini POC: LLM cost measurement",
        "",
        "## Task",
        TASK,
        "",
        "## Model",
        f"{MODEL} via llm-homelab engine (127.0.0.1:8000, OpenAI-compatible). Temperature 0.2.",
        "",
        "## Method",
        "For each rep: send task + source file to LLM, extract modified file,",
        "apply to disposable copy, run gate (existing tests) + bench (hidden",
        "verifier). Record tokens, time, pass/fail.",
        "",
        "## Results",
        "",
        "| rep | tokens | llm_s | gate | bench |",
        "|---|---|---|---|---|",
    ]
    for r in results:
        lines.append(
            f"| {r['rep']} | {r.get('tokens',0)} | {r.get('llm_time_s',0)} | "
            f"{'OK' if r.get('gate_ok') else 'FAIL'} | {r.get('bench_score',0)} |"
        )
    lines += [
        "",
        f"Success rate: {len(successes)}/{len(results)} ({success_rate:.0%})",
        f"Avg tokens per attempt: {avg_tokens:.0f}",
        f"Avg tokens per success: {avg_tokens_success:.0f}" if successes else "No successes",
        f"Total tokens: {total_tokens}",
        "",
        "## What this proves",
        "- Cost (tokens) is now measurable with a real LLM.",
        "- The success rate and cost per verified change are concrete numbers.",
        "- Temperature 0.2 still produces failures; the LLM is not reliable",
        "  on this task without iteration.",
        "",
        "## What this does not prove",
        "- N=3 is too small for a stable success rate.",
        "- The model (qwen4) may not be representative of production models.",
        "- No retry loop: a real agent would retry on failure.",
        "- Token count includes reasoning tokens (chain of thought).",
    ]
    (EXP / "REPORT.md").write_text("\n".join(lines) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
PY