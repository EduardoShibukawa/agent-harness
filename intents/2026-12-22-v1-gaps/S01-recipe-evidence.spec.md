---
kind: spec
id: AH-I003-S01
intent: AH-I003
milestone: B1
title: "Recipes run on real artifacts (H66 T04, T05, T07)"
state: draft
priority: 2
depends_on: []
needs_mac: false
draft: S01-recipe-evidence.draft.md
source: docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S01 — Recipes run on real artifacts (H66 T04, T05, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Better recipes make every later verifier better, so this goes first.

## Current state (evidence)

- Tests that cite `SPEC-H66:AC-2`, `AC-3` and `AC-7` exist for the recipe families, but they run on fixtures.
- The spec header still says T04-T08 are missing; no report shows one real run per artifact type.

## Scope

In:
- A bun runner that lists each recipe (API, CLI, harness/judge, schema, docs, metrics, sandbox, setup, data), runs its named tests and one real artifact of this repo, and writes a JSON report under `.storage/`.
- It fails when a recipe has no executed test or no real artifact.

Out:
- The UX recipe (S02) and the DoD gate (S03).
- New thresholds or providers.

## Done when

- [ ] **AC-1** Every recipe family has at least one executed test and one real artifact, or the run fails.
- [ ] **AC-2** Judge evidence covers tamper, offline and under-classification cases.
- [ ] **AC-3** Docs, metrics and data recipes pass.
- [ ] **BC** Boundary check: all recipes run on this repo's own artifacts.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
bun test scripts/recipe_evidence.test.ts
# AC-2
(cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_judge.py tests/test_judge_cascade.py tests/test_calibrate.py)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/verify/docs_check_test.exs test/workshop/metrics/projection_test.exs) && (cd data-ml && TMPDIR=$(mktemp -d) uv run pytest -q tests/test_verify_etl.py tests/test_schema_packaging.py)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S01:AC-$n" -- \
  scripts/recipe_evidence.test.ts || exit 1; done
# BC
mise run recipes:evidence && jq -e '(.recipes | length) >= 9 and all(.recipes[]; .tests_run > 0 and .artifact != null)' .storage/receipts/recipes.json
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | no recipe without a test and an artifact |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (`mise.toml`)**.
- 1 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `scripts/recipe_evidence.ts`
- `scripts/recipe_evidence.test.ts`
- `mise.toml`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S01:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
