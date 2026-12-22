---
kind: spec
id: AH-I003-S07
intent: AH-I003
milestone: B3
title: "Record the outcome of real merges (H64 T06)"
state: draft
priority: 2
depends_on: [AH-I003-S06]
needs_mac: false
draft: S07-merge-outcomes.draft.md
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

# AH-I003-S07 — Record the outcome of real merges (H64 T06)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H64-ci-cd-auto-merge-and-setup`](../../docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The regret-free merge rate needs merges as data.

## Current state (evidence)

- `Workshop.Merge.Outcome` validates and appends a record, and has tests, but no caller in `lib/`.

## Scope

In:
- `mix workshop.merge.record --pr N` reads a merged PR with `gh` (read-only) and appends the outcome.
- `--observe` marks a revert or follow-up fix within 14 days.

Out:
- Any merge, revert or push; a background observer.

## Done when

- [ ] **AC-1** A merged PR gives one record; a second run adds nothing.
- [ ] **AC-2** An open PR or missing checks is refused.
- [ ] **AC-3** A revert inside the window changes the observed state.
- [ ] **BC** Boundary check: record the already merged PR #65 from GitHub.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/record_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/record_test.exs test/workshop/merge/outcome_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/merge/record_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S07:AC-$n" -- \
  projects/orchestrator/test/workshop/merge/record_test.exs || exit 1; done
# BC
(cd projects/orchestrator && GH_LIVE=1 TMPDIR=$(mktemp -d) mix test --only merge_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | merge sha and checks equal what `gh pr view 65` returns |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/merge/github.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.merge.record.ex`
- `projects/orchestrator/test/workshop/merge/record_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S07:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Old PRs have no trace or task id: they are stored as legacy and never count for promotion.
- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
