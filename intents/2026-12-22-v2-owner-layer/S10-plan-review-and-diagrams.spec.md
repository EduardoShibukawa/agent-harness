---
kind: spec
id: AH-I004-S10
intent: AH-I004
milestone: C4
title: "Plan review with annotations and a diagram gate (H76 T03, T04)"
state: draft
priority: 3
depends_on: [AH-I004-S09]
needs_mac: false
draft: S10-plan-review-and-diagrams.draft.md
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

# AH-I004-S10 — Plan review with annotations and a diagram gate (H76 T03, T04)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H76-autonomous-intake-plan-review-and-diagrams`](../../docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The owner should review a plan by pointing at lines.

## Current state (evidence)

- `Workshop.Plan.Review.decide/3` accepts any caller and any revision; `diff/2` compares map keys, not text.
- `Workshop.Plan.Diagrams` (355 lines) is tested but no pipeline stage calls it.

## Scope

In:
- Annotations with path, line, author and trace id, append-only.
- Approve or deny bound to a revision hash; a stale revision is refused; a text diff between revisions.
- The SPEC stage fails when a required diagram is missing.

Out:
- A web UI.

## Done when

- [ ] **AC-1** A decision on an old revision is refused.
- [ ] **AC-2** A denial returns its annotations as the next input of the agent.
- [ ] **AC-3** A SPEC without the required diagrams fails its stage by line.
- [ ] **BC** Boundary check: review a real SPEC file of this repo over the socket, edit it, and decide again.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/plan_review_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/plan_review_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/diagrams_test.exs test/workshop/pipeline/stages_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S10:AC-$n" -- \
  projects/orchestrator/test/workshop/plan_review_test.exs \
  projects/orchestrator/test/workshop/diagrams_test.exs \
  projects/orchestrator/test/workshop/pipeline/stages_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only review_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the first decision becomes stale after the edit |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 300 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/plan/review.ex`
- `projects/orchestrator/lib/workshop/plan/annotations.ex`
- `projects/orchestrator/lib/workshop/server/review.ex`
- `projects/orchestrator/lib/workshop/pipeline/stages.ex`
- `projects/orchestrator/test/workshop/plan_review_test.exs`
- `projects/orchestrator/test/workshop/diagrams_test.exs`
- `projects/orchestrator/test/workshop/pipeline/stages_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S10:AC-n`. |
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

No open question. The SPEC still needs the owner's approval.
