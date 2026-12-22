---
kind: spec
id: AH-I004-S11
intent: AH-I004
milestone: C4
title: "Approved intents run by themselves and wake the owner when needed (H76 T05)"
state: draft
priority: 3
depends_on: [AH-I004-S08, AH-I004-S09, AH-I004-S10]
needs_mac: true
draft: S11-autonomous-runner.draft.md
source: docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S11 — Approved intents run by themselves and wake the owner when needed (H76 T05)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H76-autonomous-intake-plan-review-and-diagrams`](../../docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

This is the V2 promise: approve once, answer questions, see evidence.

## Current state (evidence)

- `Autonomy.Runner.run/3` crashes on the first failed stage because its reducer only matches `{:ok, _}`; the server calls it with no stages.
- `TriggerPolicy` treats missing confidence as full confidence, and does not know cost, budget or promotion.

## Scope

In:
- Pull approved intents, run the stages, retry within a fixed budget, and ask through the inbox.
- Owner triggers: risk, low or missing confidence, failed verify after budget, cost, promotion.

Out:
- Merge, push, or running SPECs from `intents/`, which the executor does.

## Done when

- [ ] **AC-1** A failed stage uses the budget, then wakes the owner; it never crashes the runner.
- [ ] **AC-2** Missing risk or confidence wakes the owner.
- [ ] **AC-3** A question does not stop other intents.
- [ ] **BC** Boundary check: one approved low-risk intent runs from queue to evidence with the local model.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/autonomy_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/autonomy_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/autonomy_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S11:AC-$n" -- \
  projects/orchestrator/test/workshop/autonomy_test.exs || exit 1; done
# BC
(cd projects/orchestrator && CAVACO_LIVE=1 TMPDIR=$(mktemp -d) mix test --only autonomy_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | no human step between approval and evidence; the event log shows each stage |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/autonomy/runner.ex`
- `projects/orchestrator/lib/workshop/autonomy/trigger_policy.ex`
- `projects/orchestrator/lib/workshop/server.ex`
- `projects/orchestrator/test/workshop/autonomy_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S11:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A runaway loop costs money and GPU time: fixed budget, one GPU job at a time, and `pause: true` stops it.
- Revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: the Mac runner only has the jobs `verify`, `doctor` and `dogfood`. How does this live check run? | (a) add a `live-tests` job to `scripts/mac_runner_job.ts`; (b) you run it by hand on the Mac | (a), once, for all SPECs that need it | | |
| Q2 | Blocking: which limits wake you? | (a) 2 failed verifications or 60 minutes per intent; (b) other numbers | (a): it matches the retry policy for medium risk | | |
