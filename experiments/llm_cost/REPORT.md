# Mini POC: LLM cost measurement

## Task
Add a `--min-accuracy` flag to the hkit-judge-eval CLI. When provided, the verdict must be FAIL (exit code 1) if any dimension's accuracy is below the given threshold. The flag takes a float value.

## Model
qwen4_moe via llm-homelab engine (127.0.0.1:8000, OpenAI-compatible). Temperature 0.2.

## Method
For each rep: send task + source file to LLM, extract modified file,
apply to disposable copy, run gate (existing tests) + bench (hidden
verifier). Record tokens, time, pass/fail.

## Results

| rep | tokens | llm_s | gate | bench |
|---|---|---|---|---|
| 0 | 8326 | 46.5 | OK | 1.0 |
| 1 | 8409 | 47.5 | OK | 1.0 |
| 2 | 8000 | 43.5 | OK | 1.0 |

Success rate: 3/3 (100%)
Avg tokens per attempt: 8245
Avg tokens per success: 8245
Total tokens: 24735

## What this proves
- Cost (tokens) is now measurable with a real LLM.
- The success rate and cost per verified change are concrete numbers.
- Temperature 0.2 still produces failures; the LLM is not reliable
  on this task without iteration.

## What this does not prove
- N=3 is too small for a stable success rate.
- The model (qwen4) may not be representative of production models.
- No retry loop: a real agent would retry on failure.
- Token count includes reasoning tokens (chain of thought).
