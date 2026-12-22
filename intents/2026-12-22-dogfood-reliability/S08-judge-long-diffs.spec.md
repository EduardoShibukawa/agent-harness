---
kind: spec
id: AH-I002-S08
intent: AH-I002
milestone: A3
title: "The cheap judge gives a verdict on long diffs"
state: draft
priority: 3
depends_on: [AH-I002-S07]
needs_mac: true
draft: S08-judge-long-diffs.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
judge:
  verdict: null
  family: null
  model: null
  rubric: null
  spec_hash: null
  at: null
  findings: null
pr: null
updated: 2026-12-22
---

# AH-I002-S08 — The cheap judge gives a verdict on long diffs

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

JEV gave no usable verdict on diffs of about 1000 lines, so every large change needs the expensive judge (queue item A2d).

## Current state (evidence)

- Garbled or missing verdicts in several runs; useful findings on short diffs.
- The JEV client is an untracked helper outside git, so nobody can test or reproduce it.

## Scope

In:
- A committed bun adapter that splits the diff by file into chunks of at most 300 lines and judges each one.
- Combine fail-closed: any fail is fail; any missing or invalid verdict is escalate; confidence is the minimum.
- A `judge:cascade` mise task usable as `WORKSHOP_JUDGE_CMD`.

Out:
- Replacing the System-2 judge on critical paths.
- Prompt tuning beyond structured output.

## Done when

- [ ] **AC-1** Chunks never exceed 300 lines and lose no diff line.
- [ ] **AC-2** One failing chunk fails the whole; one unparsable chunk escalates.
- [ ] **AC-3** The key never appears in argv, output or errors.
- [ ] **BC-1** Boundary check: a planted defect in a diff of at least 900 lines, judged by the real model.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
bun test scripts/judge_cascade.test.ts
# AC-2
bun test scripts/judge_cascade.test.ts
# AC-3
bun test scripts/judge_cascade.test.ts
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S08:AC-$n" -- \
  scripts/judge_cascade.test.ts \
  scripts/judge_cascade.live.test.ts || exit 1; done
# BC-1
JUDGE_LIVE=1 bun test scripts/judge_cascade.live.test.ts
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | mac | verdict is `fail` with the planted file named, in 3 of 3 runs |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S07; needs_mac: true; priority: 3.

- S07 must be `done` first.

## Size and risk

- Risk class: **critical (`mise.toml`)**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `scripts/judge_cascade.ts`
- `scripts/judge_cascade.test.ts`
- `scripts/judge_cascade.live.test.ts`
- `mise.toml`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S08:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC-1` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A defect that spans two chunks can be missed; critical paths still go to System-2.
- Unset `WORKSHOP_JUDGE_CMD` to turn it off.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Blocking: the judge model costs money per call. What is the limit? | (a) a monthly cap you name; (b) a cap per PR; (c) no paid judge | (b): it is easy to enforce in the adapter and bounds each change | | | |
| Q2 | Blocking: where does the live check get its key? | (a) you run it on your Mac; (b) a CI secret, `main` and manual runs only | (a): no new secret in CI | | | |
