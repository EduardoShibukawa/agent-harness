---
kind: spec
id: AH-I004-S04
intent: AH-I004
milestone: C2
title: "Workshop runs on Cavaco, with an optional hkit bridge (H73 T09, H74 T01, T03)"
state: draft
priority: 2
depends_on: [AH-I004-S02, AH-I002-S05]
needs_mac: true
draft: S04-workshop-over-cavaco.draft.md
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

# AH-I004-S04 — Workshop runs on Cavaco, with an optional hkit bridge (H73 T09, H74 T01, T03)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H74-workshop-v2-owner-layer`](../../docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Two agent loops means every fix is done twice.

## Current state (evidence)

- `Workshop.Agent` keeps its own loop and curl client; Cavaco is used only for secrets and in the demo.
- `Workshop.Extensions.Loader.load/1` does nothing.
- `Workshop.Extensions.load/1` evaluates every `.exs` in the target worktree without a trust check.

## Scope

In:
- `Workshop.Agent` delegates to `Cavaco.Loop`; its own tools register through the public API.
- The loader uses Cavaco context loaders; `.exs` files load only from trusted scopes.
- Without `hkit` on PATH, its tools are skipped and Workshop gates stay fail-closed.

Out:
- Changing the goal loop contract: error kinds, usage and records stay as AH-I002 left them.

## Done when

- [ ] **AC-1** The goal scenarios pass unchanged on the new loop.
- [ ] **AC-2** An untrusted `.exs` is not evaluated and leaves an event.
- [ ] **AC-3** With `hkit` absent the tools are skipped; a gate that needs it fails.
- [ ] **AC-4** Workshop calls only documented Cavaco modules.
- [ ] **BC** Boundary check: one small real goal on the local model.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only scenario)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/extensions_loader_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/hkit_bridge_test.exs)
# AC-4
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/agent_cavaco_test.exs test/workshop/agent_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I004-S04:AC-$n" -- \
  projects/orchestrator/test/workshop/agent_cavaco_test.exs \
  projects/orchestrator/test/workshop/agent_test.exs \
  projects/orchestrator/test/workshop/extensions_loader_test.exs \
  projects/orchestrator/test/workshop/hkit_bridge_test.exs || exit 1; done
# BC
(cd projects/orchestrator && CAVACO_LIVE=1 TMPDIR=$(mktemp -d) mix test --only goal_live)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | status `complete`, tokens above 0, turns no worse than the same goal on `main` (3 runs each) |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 300 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/agent.ex`
- `projects/orchestrator/lib/workshop/agent/cavaco.ex`
- `projects/orchestrator/test/workshop/agent_cavaco_test.exs`
- `projects/orchestrator/test/workshop/agent_test.exs`
- `projects/orchestrator/lib/workshop/extensions.ex`
- `projects/orchestrator/lib/workshop/extensions/loader.ex`
- `projects/orchestrator/lib/workshop/harness/hkit.ex`
- `projects/orchestrator/test/workshop/extensions_loader_test.exs`
- `projects/orchestrator/test/workshop/hkit_bridge_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S04:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- This is the tool that runs our own work: run the goal loop from the merged tree, never from the worktree being changed.
- Keep the old loop behind an option for one milestone; revert removes the switch.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: the Mac runner only has the jobs `verify`, `doctor` and `dogfood`. How does this live check run? | (a) add a `live-tests` job to `scripts/mac_runner_job.ts`; (b) you run it by hand on the Mac | (a), once, for all SPECs that need it | | |
