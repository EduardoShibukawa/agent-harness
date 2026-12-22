---
kind: spec
id: AH-I002-S06
intent: AH-I002
milestone: A3
title: "Cavaco never returns an empty answer as success"
state: draft
priority: 2
depends_on: []
needs_mac: false
draft: S06-cavaco-nil-text.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I002-S06 — Cavaco never returns an empty answer as success

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

`workshop.demo --real` cannot finish because the loop returns `{:ok, nil, ...}` (queue item A2c).

## Current state (evidence)

- `apps/cavaco/lib/cavaco/loop.ex` turns every provider error into a nil text inside `:ok`, so the reason is lost.
- A message with null content (possible with reasoning models) also passes as a final answer.
- Which of the two happened with the free models is not confirmed; the fix must tell them apart.

## Scope

In:
- Return `{:error, reason}` for a provider error and for an empty final answer.
- Keep `reasoning_content` presence as a diagnostic flag, never as the answer.
- Update the caller in `workshop.demo`.

Out:
- Tool calling (AH-I004-S01).

## Done when

- [ ] **AC-1** A provider error comes back as `{:error, reason}`.
- [ ] **AC-2** Null or empty content is `{:error, :empty_answer}`, with a flag when only reasoning was returned.
- [ ] **AC-3** `workshop.demo` reports the reason and stays fail-closed.
- [ ] **BC** Boundary check: a real call with an invalid key returns the HTTP status instead of nil.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/loop_test.exs)
# AC-2
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/loop_test.exs test/cavaco/provider_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/demo_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S06:AC-$n" -- \
  apps/cavaco/test/cavaco/loop_test.exs \
  apps/cavaco/test/cavaco/provider_test.exs \
  apps/cavaco/test/cavaco/live_auth_test.exs \
  projects/orchestrator/test/workshop/demo_test.exs || exit 1; done
# BC
(cd apps/cavaco && CAVACO_LIVE=1 mix test --only live_auth)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the result is an error that contains 401 |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 230 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `apps/cavaco/lib/cavaco/loop.ex`
- `apps/cavaco/lib/cavaco/provider.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`
- `apps/cavaco/test/cavaco/loop_test.exs`
- `apps/cavaco/test/cavaco/provider_test.exs`
- `apps/cavaco/test/cavaco/live_auth_test.exs`
- `projects/orchestrator/test/workshop/demo_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S06:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- `Cavaco.Loop.run/4` changes its error contract; its only production caller is updated in the same slice.
- Revert to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
