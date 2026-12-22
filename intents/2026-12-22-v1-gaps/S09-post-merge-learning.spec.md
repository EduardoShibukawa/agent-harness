---
kind: spec
id: AH-I003-S09
intent: AH-I003
milestone: B3
title: "A failed merge becomes a learning proposal (H64 T07)"
state: draft
priority: 3
depends_on: [AH-I003-S07]
needs_mac: false
draft: S09-post-merge-learning.draft.md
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

# AH-I003-S09 — A failed merge becomes a learning proposal (H64 T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H64-ci-cd-auto-merge-and-setup`](../../docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Closes the loop from a bad merge to a guardrail.

## Current state (evidence)

- `Workshop.Merge.Failure` has policy, root cause and proposal functions with tests, but no caller in `lib/`.

## Scope

In:
- From an outcome marked reverted, write a proposal with evidence and a required regression test.
- Offer the compact entry to the next session.

Out:
- Running a revert; editing thresholds, core or CI.

## Done when

- [ ] **AC-1** A reverted outcome gives one proposal with provenance.
- [ ] **AC-2** Without a regression test, or on a protected path, there is no proposal.
- [ ] **BC** Boundary check: a real `git revert` in a temporary repo drives the whole path.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/learning_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/learning_test.exs test/workshop/merge/failure_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2; do git grep --untracked -q "AH-I003-S09:AC-$n" -- \
  projects/orchestrator/test/workshop/merge/learning_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only revert_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | one proposal; no threshold change |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 220 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/merge/learning.ex`
- `projects/orchestrator/lib/workshop/merge/failure.ex`
- `projects/orchestrator/test/workshop/merge/learning_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S09:AC-n`. |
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
