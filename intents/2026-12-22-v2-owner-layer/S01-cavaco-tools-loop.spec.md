---
kind: spec
id: AH-I004-S01
intent: AH-I004
milestone: C1
title: "Cavaco can call tools (H73 T03)"
state: draft
priority: 1
depends_on: [AH-I002-S06]
needs_mac: true
draft: S01-cavaco-tools-loop.draft.md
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

# AH-I004-S01 — Cavaco can call tools (H73 T03)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H73-minimal-agent-product`](../../docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Nothing else in V2 is real until the agent can use a tool.

## Current state (evidence)

- `Cavaco.Tools.register/3` stores nothing, `list/1` returns `[]` and `execute/3` always answers `unknown tool`.
- `Cavaco.Loop` never sends `tools` to the provider, handles only `{:error, _}` from a tool, and sends tool results without the assistant message that asked for them.
- The `:observe` callback is accepted and ignored.

## Scope

In:
- A tool registry with `read_file`, `write_file`, `edit_file`, `search` and `terminal`, limited to the worktree and checked by `Cavaco.Permissions`.
- The loop sends tool schemas, keeps the assistant tool-call message, handles success and error, and calls `:observe`.

Out:
- The server (S02), loaders and MCP (S03).

## Done when

- [ ] **AC-1** Each built-in tool works inside the worktree and is refused outside it, symlinks included.
- [ ] **AC-2** The second request contains the tool schemas, the assistant tool-call message and the tool result.
- [ ] **AC-3** `:observe` receives one event per model call and per tool call, redacted.
- [ ] **BC** Boundary check: a real local model reads a file through a tool and answers with its content.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/tools_test.exs)
# AC-2
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/loop_tools_test.exs)
# AC-3
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/loop_tools_test.exs test/cavaco/loop_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S01:AC-$n" -- \
  apps/cavaco/test/cavaco/tools_test.exs \
  apps/cavaco/test/cavaco/loop_tools_test.exs \
  apps/cavaco/test/cavaco/loop_test.exs \
  apps/cavaco/test/cavaco/live_tools_test.exs || exit 1; done
# BC
(cd apps/cavaco && CAVACO_LIVE=1 TMPDIR=$(mktemp -d) mix test --only live_tools)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | the random token in the file is in the answer, 3 of 3 runs |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 300 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `apps/cavaco/lib/cavaco/tools.ex`
- `apps/cavaco/lib/cavaco/tools/files.ex`
- `apps/cavaco/lib/cavaco/tools/terminal.ex`
- `apps/cavaco/test/cavaco/tools_test.exs`
- `apps/cavaco/lib/cavaco/loop.ex`
- `apps/cavaco/lib/cavaco/provider.ex`
- `apps/cavaco/test/cavaco/loop_tools_test.exs`
- `apps/cavaco/test/cavaco/loop_test.exs`
- `apps/cavaco/test/cavaco/live_tools_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S01:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- `terminal` runs commands: deny by default outside an allowed permission mode.
- Revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Blocking: the Mac runner only has the jobs `verify`, `doctor` and `dogfood`. How does this live check run? | (a) add a `live-tests` job to `scripts/mac_runner_job.ts`; (b) you run it by hand on the Mac | (a), once, for all SPECs that need it | | |
