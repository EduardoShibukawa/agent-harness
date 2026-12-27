# Mini POC: agent task with hidden verifier

## Task
Add `--min-accuracy` to `hkit-judge-eval`: fail (exit 1) when any
dimension's accuracy is below the given threshold.

## Hidden verifier
Two tests, not shown to the candidate:
- accuracy 0.0 with --min-accuracy 0.9 must exit 1
- accuracy 1.0 with --min-accuracy 0.9 must exit 0
Rubric threshold is 0.0, so only --min-accuracy can fail the verdict.

## Candidates
| candidate | approach | expected |
|---|---|---|
| 01_correct | adds flag, checks accuracy < min_accuracy | KEEP |
| 02_missing_check | adds flag, never checks it | REVERT |
| 03_wrong_comparison | uses `>` instead of `<` (inverted) | REVERT |
| 04_wrong_flag | uses `--min-acc` instead of `--min-accuracy` | REVERT |

## Results

| candidate | scores (3 reps) | median | gate | decision |
|---|---|---|---|---|
| 01_candidate | [1.0, 1.0, 1.0] | 1.0 | OK | KEEP |
| 02_candidate | [0.0, 0.0, 0.0] | 0.0 | OK | REVERT |
| 03_candidate | [0.0, 0.0, 0.0] | 0.0 | OK | REVERT |
| 04_candidate | [0.0, 0.0, 0.0] | 0.0 | FAIL | REVERT |

## What this proves
- The method (paired, replicated, thresholded) produces a clear KEEP/REVERT
  decision per candidate.
- A wrong implementation is caught by the hidden verifier, not by the gate.
- The gate (existing tests) passes for all candidates that compile; the
  bench (hidden test) is what separates correct from incorrect.

## What this does not prove
- No LLM was involved. Candidates are hand-written patches, not model
  proposals. Token cost is not measured here.
- The hidden verifier was written by the same person who wrote the task.
  In a real run the verifier is written by a different author.
- N=3 reps with deterministic patches gives zero variance. A real agent
  run would show variance and a real noise floor.

## The number that matters
Pass/fail of the hidden verifier, not a score in a file. The candidate
that passes the hidden test is KEEP; the rest are REVERT. That is the
metric: verified change or not.
