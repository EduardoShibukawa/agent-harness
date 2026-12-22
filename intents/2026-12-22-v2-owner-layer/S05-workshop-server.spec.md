---
kind: spec
id: AH-I004-S05
intent: AH-I004
milestone: C2
title: "The Workshop server is supervised and authenticated (H74 T02)"
state: draft
priority: 2
depends_on: [AH-I004-S04]
needs_mac: false
draft: S05-workshop-server.draft.md
source: docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S05 — The Workshop server is supervised and authenticated (H74 T02)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H74-workshop-v2-owner-layer`](../../docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Intake, inbox and review all go through this server, and it has never been started for real.

## Current state (evidence)

- `Workshop.Server` is not in the supervision tree and has no test.
- `peer_check` compares the owner of the socket file, not the connected peer.
- `plan.review.decide` turns client text into atoms, and error messages are dropped before the reply.

## Scope

In:
- Supervised start, refused in a sandboxed or shimmed shell; a real peer check that reuses `Workshop.Channel.Peer`.
- `submit`, `status`, `stream`, `answer` and `cancel`; errors with code, message and trace id.
- A thin client in `mix workshop.channel`.

Out:
- HTTP; intake and inbox rules (S09).

## Done when

- [ ] **AC-1** Every method answers over a socket; an unknown one gives an error with message and trace id.
- [ ] **AC-2** A peer that is not the owner is refused, and client text never creates atoms.
- [ ] **AC-3** A crash restarts the server and leaves no stale socket.
- [ ] **BC** Boundary check: server and client run as two OS processes.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/server_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/server_auth_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/server_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S05:AC-$n" -- \
  projects/orchestrator/test/workshop/server_test.exs \
  projects/orchestrator/test/workshop/server_auth_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only server_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | submit, stream and cancel work; socket mode is 0600 in a 0700 folder |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/server.ex`
- `projects/orchestrator/lib/workshop/protocol.ex`
- `projects/orchestrator/lib/workshop/application.ex`
- `projects/orchestrator/test/workshop/server_test.exs`
- `projects/orchestrator/test/workshop/server_auth_test.exs`
- `projects/orchestrator/lib/workshop/server/tasks.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.channel.ex`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S05:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- The channel broker stays the owner's execution path and is not changed.
- Revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
