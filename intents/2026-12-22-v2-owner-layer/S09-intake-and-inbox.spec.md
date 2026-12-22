---
kind: spec
id: AH-I004-S09
intent: AH-I004
milestone: C4
title: "Intake and decision inbox are safe and durable (H76 T01, T02)"
state: draft
priority: 2
depends_on: [AH-I004-S05]
needs_mac: false
draft: S09-intake-and-inbox.draft.md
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

# AH-I004-S09 — Intake and decision inbox are safe and durable (H76 T01, T02)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H76-autonomous-intake-plan-review-and-diagrams`](../../docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Owner approval is the main safety gate of V2, and today a client can forge it.

## Current state (evidence)

- `intake.approve` takes the list of owners from the request, and an empty list approves anyone.
- `Intake.Queue.enqueue/2` stores the raw intent when redaction fails.
- `inbox.open` through the server is never saved; clients choose the file paths.
- None of these modules has a test.

## Scope

In:
- Owner identity from the authenticated peer; paths from server config.
- Redaction failure refuses the write; approval is bound to a content hash.
- An answer reaches the waiting task without blocking it; a second pickup is a no-op.

Out:
- Slack and alert connectors; approving SPECs in `intents/`, which follows `intents/README.md`.

## Done when

- [ ] **AC-1** A client cannot approve by sending an owner name or list.
- [ ] **AC-2** If redaction fails nothing is written; a changed intent loses its approval.
- [ ] **AC-3** Open, list, answer, cancel and expire survive a restart; a second answer is an error.
- [ ] **BC** Boundary check: the server is killed and restarted between question and answer.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/intake_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/intake_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/inbox_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S09:AC-$n" -- \
  projects/orchestrator/test/workshop/intake_test.exs \
  projects/orchestrator/test/workshop/inbox_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only inbox_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the question is still there and the answer reaches the task |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/intake/align.ex`
- `projects/orchestrator/lib/workshop/intake/queue.ex`
- `projects/orchestrator/lib/workshop/server/intake.ex`
- `projects/orchestrator/lib/workshop/server.ex`
- `projects/orchestrator/test/workshop/intake_test.exs`
- `projects/orchestrator/lib/workshop/inbox.ex`
- `projects/orchestrator/lib/workshop/inbox/store.ex`
- `projects/orchestrator/lib/workshop/server/inbox.ex`
- `projects/orchestrator/test/workshop/inbox_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S09:AC-n`. |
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
| Q1 | Which triggers come first? | (a) agent chat and GitHub issue; (b) also schedule; (c) all five of SPEC-H76 | (a): both can be tested without new accounts | | |
