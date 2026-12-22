---
kind: spec
id: AH-I003-S06
intent: AH-I003
milestone: B3
title: "Append-only decision records bound to hashes (H61 T03)"
state: draft
priority: 2
depends_on: [AH-I003-S03]
needs_mac: false
draft: S06-decision-records.draft.md
source: docs/apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S06 — Append-only decision records bound to hashes (H61 T03)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H61-orchestrator-adlc`](../../docs/apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Autonomy can only grow on records nobody can edit unnoticed.

## Current state (evidence)

- `EventLog` stores a `payload_hash`, and its docs list the `autonomy.*` event types.
- SPEC-H61 T03 asks for reviewer separation; no decision module exists yet.

## Scope

In:
- One module that writes review and autonomy decisions with artifact hash, actor and model family.
- Refuse a review by the author or without an artifact hash; detect a changed payload on read.

Out:
- Promotion rules (S08).

## Done when

- [ ] **AC-1** A decision without an artifact hash is refused.
- [ ] **AC-2** A review by the same actor as the implementation is refused.
- [ ] **AC-3** A payload edited in the database is reported on read.
- [ ] **BC** Boundary check: a row is changed with a direct SQL update in a real database file.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/state/decisions_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/state/decisions_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/state/decisions_test.exs test/workshop/state/event_log_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S06:AC-$n" -- \
  projects/orchestrator/test/workshop/state/decisions_test.exs \
  projects/orchestrator/test/workshop/state/event_log_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only tamper_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the read returns a tamper error |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/state/decisions.ex`
- `projects/orchestrator/lib/workshop/state/event_log.ex`
- `projects/orchestrator/test/workshop/state/decisions_test.exs`
- `projects/orchestrator/test/workshop/state/event_log_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S06:AC-n`. |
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
