---
kind: spec
id: AH-I004-S08
intent: AH-I004
milestone: C3
title: "Evals and the first V2 dogfood slice (H74 T06, T07)"
state: draft
priority: 2
depends_on: [AH-I004-S07, AH-I003-S05]
needs_mac: true
draft: S08-evals-and-dogfood-slice.draft.md
source: docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S08 — Evals and the first V2 dogfood slice (H74 T06, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H74-workshop-v2-owner-layer`](../../docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The first proof that the V2 pipeline catches a regression.

## Current state (evidence)

- `Workshop.Dogfood.Slice.run/1` returns `ok` without doing anything.
- `Workshop.Eval.Dataset.decision/1` answers `keep` for any five records.

## Scope

In:
- The keep or drop decision uses results and a fixed sample.
- The slice runs one repo SPEC in a temporary worktree; a planted regression must fail the baseline.

Out:
- Auto-merge or push.

## Done when

- [ ] **AC-1** Below the sample the answer is `insufficient_data`; worse results give `drop`.
- [ ] **AC-2** The slice records stages, model, tokens and one trace id.
- [ ] **AC-3** The planted regression returns non-zero.
- [ ] **BC** Boundary check: the slice with the real local model, then again with the planted regression.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/eval/dataset_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/dogfood_slice_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/dogfood_slice_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S08:AC-$n" -- \
  projects/orchestrator/test/workshop/eval/dataset_test.exs \
  projects/orchestrator/test/workshop/dogfood_slice_test.exs || exit 1; done
# BC
(cd projects/orchestrator && CAVACO_LIVE=1 TMPDIR=$(mktemp -d) mix test --only slice_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | the first run seeds or passes; the second fails at the baseline |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/eval/dataset.ex`
- `projects/orchestrator/lib/workshop/dogfood/slice.ex`
- `projects/orchestrator/test/workshop/eval/dataset_test.exs`
- `projects/orchestrator/test/workshop/dogfood_slice_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S08:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: the Mac runner only has the jobs `verify`, `doctor` and `dogfood`. How does this live check run? | (a) add a `live-tests` job to `scripts/mac_runner_job.ts`; (b) you run it by hand on the Mac | (a), once, for all SPECs that need it | | |
