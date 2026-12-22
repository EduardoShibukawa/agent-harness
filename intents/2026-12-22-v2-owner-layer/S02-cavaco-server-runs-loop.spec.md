---
kind: spec
id: AH-I004-S02
intent: AH-I004
milestone: C1
title: "The Cavaco server runs the real loop (H73 T04, T05, T08)"
state: draft
priority: 1
depends_on: [AH-I004-S01]
needs_mac: false
draft: S02-cavaco-server-runs-loop.draft.md
source: docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S02 — The Cavaco server runs the real loop (H73 T04, T05, T08)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H73-minimal-agent-product`](../../docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

The socket API must do work, not simulate it.

## Current state (evidence)

- `Cavaco.Server.run_task` completes every task at once and returns the prompt as the result.
- `cancel` only changes a status; a later completion overwrites it.
- `Cavaco.Observability.emit/1` redacts the event and then drops it.

## Scope

In:
- `submit` runs `Cavaco.Loop` in a supervised task; `cancel` stops it; `answer` reaches a waiting task.
- Loop events feed `stream` and `inbox`, and an optional local OTLP JSON file.
- Extension hooks for `tool.call` and `model.request` run in the loop, with permission guards first.

Out:
- HTTP transport; Workshop changes.

## Done when

- [ ] **AC-1** A submitted task runs the loop and returns its text, usage and error.
- [ ] **AC-2** A cancelled task stops its worker and stays cancelled.
- [ ] **AC-3** A denied tool call cannot be allowed by a mod.
- [ ] **AC-4** Exported spans share one trace id and hold no secret.
- [ ] **BC** Boundary check: a separate OS process talks to the server over the real Unix socket.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/server_loop_test.exs)
# AC-2
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/server_loop_test.exs test/cavaco/server_test.exs)
# AC-3
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/loop_hooks_test.exs test/cavaco/extensions_test.exs)
# AC-4
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/observability_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I004-S02:AC-$n" -- \
  apps/cavaco/test/cavaco/server_loop_test.exs \
  apps/cavaco/test/cavaco/server_test.exs \
  apps/cavaco/test/cavaco/loop_hooks_test.exs \
  apps/cavaco/test/cavaco/extensions_test.exs \
  apps/cavaco/test/cavaco/observability_test.exs || exit 1; done
# BC
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test --only socket_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | submit, stream, cancel and status work from the CLI process, with documented exit codes |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 300 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `apps/cavaco/lib/cavaco/server.ex`
- `apps/cavaco/lib/cavaco/server/runner.ex`
- `apps/cavaco/lib/cavaco/application.ex`
- `apps/cavaco/test/cavaco/server_loop_test.exs`
- `apps/cavaco/test/cavaco/server_test.exs`
- `apps/cavaco/lib/cavaco/loop.ex`
- `apps/cavaco/lib/cavaco/observability.ex`
- `apps/cavaco/test/cavaco/loop_hooks_test.exs`
- `apps/cavaco/test/cavaco/extensions_test.exs`
- `apps/cavaco/test/cavaco/observability_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S02:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- `server.ex` has 510 lines: the runner goes to its own module.
- Revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
