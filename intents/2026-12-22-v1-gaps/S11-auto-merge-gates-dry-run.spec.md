---
kind: spec
id: AH-I003-S11
intent: AH-I003
milestone: B4
title: "Auto-merge gates in dry-run, up to the L3 owner gate (H64 T05)"
state: draft
priority: 3
depends_on: [AH-I003-S08, AH-I003-S09]
needs_mac: false
draft: S11-auto-merge-gates-dry-run.draft.md
source: docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S11 — Auto-merge gates in dry-run, up to the L3 owner gate (H64 T05)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H64-ci-cd-auto-merge-and-setup`](../../docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Shows what auto-merge would do before anyone allows it.

## Current state (evidence)

- `Policy.auto_merge?/2` and `audit_required?/2` exist with tests but have no caller in `lib/`.
- Kill switch and rate limit are options passed by the caller, not read from any state.

## Scope

In:
- `mix workshop.merge.plan --pr N`: a decision with every gate and its source. It has no merge code.
- Kill switch as an owner-held file, where missing or unreadable means stopped; rate from recorded merges.

Out:
- **Stops at the owner gate:** enabling the L3 pilot needs a new SPEC and a separate approval.
- ADR-H13 merges of Claude-opened PRs do not change.

## Done when

- [ ] **AC-1** With the kill switch on, missing or unreadable, the answer is no.
- [ ] **AC-2** High, critical, medium and unknown risk are always no.
- [ ] **AC-3** The code has no merge command.
- [ ] **BC** Boundary check: plan for a real merged PR.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/plan_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/plan_test.exs test/workshop/tasks/policy_test.exs)
# AC-3
! grep -rnE '"merge"|gh pr merge|/merge"' projects/orchestrator/lib/workshop/merge projects/orchestrator/lib/mix/tasks/workshop.merge.plan.ex
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S11:AC-$n" -- \
  projects/orchestrator/test/workshop/merge/plan_test.exs \
  projects/orchestrator/test/workshop/tasks/policy_test.exs || exit 1; done
# BC
(cd projects/orchestrator && GH_LIVE=1 TMPDIR=$(mktemp -d) mix test --only merge_plan_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the answer is no, and each gate shows its source |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/merge/plan.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.merge.plan.ex`
- `projects/orchestrator/test/workshop/merge/plan_test.exs`
- `projects/orchestrator/test/workshop/tasks/policy_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S11:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Someone could read a dry-run `yes` as permission: the output always says `dry_run: true`.
- Additive change; revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | What comes after this dry-run? | (a) a SPEC for the L3 pilot on `low` risk; (b) stay in dry-run until the sample is large enough; (c) drop auto-merge | (b): the policy asks for at least 30 merges with outcomes | | |
