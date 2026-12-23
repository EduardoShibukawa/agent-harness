---
kind: intent
id: AH-I010
title: "Every PR carries its artifacts, checked by a status on the PR"
state: aligning
priority: 1
requested_at: 2026-12-22
source: "owner request of 2026-12-22 in the chat, relayed by the coordinator; drafted by Claude"
milestones:
  - id: G1
    title: "A pr-artifacts status in both repos, required before merge"
    specs: [AH-I010-S01]
updated: 2026-12-22
---

# AH-I010 — Every PR carries its artifacts

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md), [`intents/EXECUTOR.md`](../EXECUTOR.md) and
> [SPEC-H80](../../docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md).
> Shared with `llm-homelab`: the SPEC delivers one PR in each repo.

## Goal

In the owner's words (2026-12-22): "deveriamos ter uma regra para todo PR vir com artifacts."
A PR without the artifacts SPEC-H80 asks for cannot merge, and the PR shows which one is missing.

## For whom

The owner, who opens a PR's Artifacts tab and expects the Intent, the review and the evidence
there; the review and merge rounds, which need a mechanical yes or no instead of remembering.

## Context

- SPEC-H80 §4 defines the names (`Intent`, `Verification`, `Bench A-B`, `Review`,
  `Fixes and decisions`) and their pins, and says merge gates stay check runs, not artifacts.
- On 2026-12-22 PRs merged without artifacts (for example agent-harness #77); 28 were
  back-filled by hand. The same day the owner's rule "Every PR comes with its artifacts" went
  into the Merge section of both intent files, and the merge round checks it by hand.
- AH-I007-S02 (draft) adds a script that publishes artifacts; this INTENT adds the gate that
  checks they are there. Neither depends on the other.

## Done when

- [ ] Both repos have a `pr-artifacts` commit status on every PR head that is `failure` with the
      missing names when a required artifact is missing, `pending` while the review has not
      happened, and `success` when all are there. (S01)
- [ ] The "Every PR comes with its artifacts" merge rule in both intent files names the
      `pr-artifacts` status as its check. (S01)
- [ ] One real PR in each repo went `pending` → `success` through a normal review round. (S01)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Rule tests | `bun test scripts/pr_artifacts_check.test.ts` | cloud | all pass |
| Live status | the `pr-artifacts` workflow on a real PR | cloud | `pending` before review, `success` after |

## Constraints

- Workflows stay least-privilege: `pull-requests: read`, `statuses: write`, nothing else; the
  workflow never checks out or runs PR code.
- Public repos: the status description holds artifact names only.

## Non-goals

- Publishing artifacts (the rounds do it; AH-I007-S02 scripts it).
- Judging what an artifact says; the review does that.
- Branch protection settings (the owner's).

## Open questions

| # | Question | Blocking | Answer |
|---|---|---|---|
| 1 | Exception for docs-only PRs? | no | Default: none, the owner asked for every PR; `Intent`, `Review` and `Fixes and decisions` are cheap. |
| 2 | Required in branch protection? | no | Default: the owner turns it on after S01 lands; until then the merge round reads the status. |

## SPECs

| SPEC | Title | State | Depends on |
|---|---|---|---|
| [AH-I010-S01](S01-pr-artifacts-status.spec.md) | `pr-artifacts` status in both repos | judging | — |
