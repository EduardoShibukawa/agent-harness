---
kind: spec
id: AH-I004-S15
intent: AH-I004
milestone: C6
title: "Useful memory is promoted, the rest expires (H78 T04, T05)"
state: draft
priority: 4
depends_on: [AH-I004-S14, AH-I004-S08]
needs_mac: true
draft: S15-memory-learning.draft.md
source: docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S15 — Useful memory is promoted, the rest expires (H78 T04, T05)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H78-memory-and-okf-knowledge`](../../docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Memory that only grows becomes noise.

## Current state (evidence)

- `Memory.Promotion` promotes whatever is already marked `good` and stores only a title, without provenance.
- `Memory.Retention` removes archived files only; there is no size or age limit.

## Scope

In:
- Score finished sessions with the judge; promote with trace id and source; archive the rest.
- Age and size limits; export and import as OKF, readable in Obsidian.

Out:
- Editing AGENTS.md, skills or thresholds from memory.

## Done when

- [ ] **AC-1** Without a judge verdict nothing is promoted; a promoted item names its source.
- [ ] **AC-2** Retention keeps disk under the limit and never deletes required memory.
- [ ] **AC-3** Export then import gives the same bundles.
- [ ] **BC** Boundary check: run on the session memory of a real pipeline run.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/promotion_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/retention_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/export_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S15:AC-$n" -- \
  projects/orchestrator/test/workshop/memory/promotion_test.exs \
  projects/orchestrator/test/workshop/memory/retention_test.exs \
  projects/orchestrator/test/workshop/memory/export_test.exs || exit 1; done
# BC
(cd projects/orchestrator && JUDGE_LIVE=1 TMPDIR=$(mktemp -d) mix test --only memory_learning_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | at least one item is judged, and each promoted item links to its trace |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/memory/promotion.ex`
- `projects/orchestrator/test/workshop/memory/promotion_test.exs`
- `projects/orchestrator/lib/workshop/memory/retention.ex`
- `projects/orchestrator/lib/workshop/memory/export.ex`
- `projects/orchestrator/test/workshop/memory/retention_test.exs`
- `projects/orchestrator/test/workshop/memory/export_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S15:AC-n`. |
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
