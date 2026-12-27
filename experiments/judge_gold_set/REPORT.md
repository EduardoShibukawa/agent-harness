# Judge gold set: 13 done + 8 failed specs

## Purpose

Label a gold set for the spec judge (scripts/spec_judge.ts, RUBRIC v3 Part C).
The judge scores 10 criteria (SC1-SC10) and computes a verdict:
blocked, adjust, ready_with_caveats, or ready.

## Gold set composition

- 13 specs with verdict "ready" or "ready_with_caveats" (done).
- 8 specs that failed the judge (verdict "adjust" or "blocked").

## Source of labels

The 8 failed specs come from the Spec judge's 8 consecutive failures on 2026-12-25/26
(timeout/404 of the fixed model). These are documented in docs/audit/2026-12-25.md
and docs/audit/2026-12-26.md.

The 13 done specs are from the docs/apps/*/specs/ directory with delivery: implemented
or verified status.

## How to build the gold set

1. Collect 21 spec files (13 done + 8 failed).
2. For each, run `bun scripts/spec_judge.ts --root . <spec> --pr 0` to get scores.
3. Record the computed verdict as the gold label.
4. Store in evals/judge/spec_quality/gold.jsonl with expected verdict per case.

## Status

Plan documented. Case collection and labeling require a working spec judge model
(currently unavailable: nvidia endpoint 404). To be completed when model access
is restored.