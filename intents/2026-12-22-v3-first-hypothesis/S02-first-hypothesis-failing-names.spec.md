---
kind: spec
id: AH-I005-S02
intent: AH-I005
milestone: D1
title: "First hypothesis: naming the failing checks saves turns"
state: draft
priority: 2
depends_on: [AH-I005-S01, AH-I002-S01, AH-I002-S05]
needs_mac: true
draft: S02-first-hypothesis-failing-names.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I005-S02 — First hypothesis: naming the failing checks saves turns

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

This is the first V3 loop: a written hypothesis, a baseline, an A/B on real runs and an owner decision. It comes from item 12 of the open items (name the failing check, surface errors).

## Current state (evidence)

- Today `Workshop.Goal.build_feedback/2` sends the last 2000 characters of the verifier output, which can miss the failing name.
- Dogfood tasks took between 1 and 6 turns, but on different tasks and models, so there is no baseline yet.

## Scope

In:
- **Hypothesis:** with the failing check names first in the feedback, the median number of turns to a green verifier drops by at least 20%.
- **A:** current feedback. **B:** names, then the tail. One flag, off by default; same model, tasks and turn limit.
- Three frozen tasks with at least one failing first turn, 5 runs per side and task (30 runs), interleaved.
- **Guardrails:** success rate not lower, tokens per run at most 10% higher, no gamed verifier.

Out:
- Promoting B without the owner; testing a second change at the same time.

## Done when

- [ ] **AC-1** With the flag off the feedback is byte for byte the same as today.
- [ ] **AC-2** With the flag on, the names come first and the size limit holds.
- [ ] **AC-3** The analysis refuses fewer than 30 runs, mixed models or a changed task hash.
- [ ] **AC-4** The verdict is one of promote, keep behind the flag, drop or inconclusive, computed from the records.
- [ ] **BC** Boundary check: the 30 real runs, analysed from their records only.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal_feedback_test.exs test/workshop/goal_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal_feedback_test.exs)
# AC-3
bun test scripts/goal_ab.test.ts
# AC-4
bun test scripts/goal_ab.test.ts
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I005-S02:AC-$n" -- \
  projects/orchestrator/test/workshop/goal_feedback_test.exs \
  projects/orchestrator/test/workshop/goal_test.exs \
  scripts/goal_ab.test.ts || exit 1; done
# BC
bun scripts/goal_ab.ts --report .storage/experiments/failing-names.json
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | 30 valid records and a verdict; a negative result also closes this SPEC |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/goal.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `projects/orchestrator/test/workshop/goal_feedback_test.exs`
- `projects/orchestrator/test/workshop/goal_test.exs`
- `scripts/goal_ab.ts`
- `scripts/goal_ab.test.ts`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I005-S02:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- With 5 runs per cell only a large effect is visible: a small one is reported as inconclusive.
- The flag stays off until the owner decides.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: is this the right first hypothesis? | (a) failing names in feedback; (b) provider fallback raises the share of runs that reach a verdict; (c) judge chunking agrees with System-2 on long diffs | (a): one flag, one metric, no dependency on provider outages | | |
| Q2 | Blocking: 30 runs may take many GPU hours. What is the limit? | (a) 30 runs at night over several days; (b) 3 runs per cell, 18 in total; (c) free cloud models | (a), after one timed run sets the real duration | | |
