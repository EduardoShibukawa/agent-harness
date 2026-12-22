---
kind: spec
id: AH-I004-S03
intent: AH-I004
milestone: C1
title: "Skills, packages, MCP, memory file and checkpoints work (H73 T06, T07)"
state: draft
priority: 3
depends_on: [AH-I004-S02]
needs_mac: false
draft: S03-cavaco-parity-extensions.draft.md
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

# AH-I004-S03 — Skills, packages, MCP, memory file and checkpoints work (H73 T06, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H73-minimal-agent-product`](../../docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Parity features exist as files; several do not do what they say.

## Current state (evidence)

- `Cavaco.MCP` opens a process but never sends `initialize` or `tools/list`.
- `Cavaco.Memory.append/2` writes the old content again on every call.
- `Cavaco.ScriptRunner.run/4` does not check that the script was declared.
- `Cavaco.Packages` accepts a manifest without permissions.

## Scope

In:
- MCP handshake and tool registration over stdio.
- Fix memory append; make a checkpoint restorable.
- Undeclared scripts and packages without permissions fail closed.

Out:
- Remote MCP, a hosted marketplace, vector memory.

## Done when

- [ ] **AC-1** MCP tools from a stdio server appear in the registry and can be called; a dead server is an error, not a crash.
- [ ] **AC-2** Two appends give two notes; a checkpoint restores a changed file.
- [ ] **AC-3** An undeclared script or a package without permissions is refused.
- [ ] **BC** Boundary check: a real MCP stdio server written in bun, started as a child process.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/mcp_test.exs)
# AC-2
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/memory_test.exs test/cavaco/checkpoint_test.exs)
# AC-3
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test test/cavaco/script_runner_test.exs test/cavaco/packages_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S03:AC-$n" -- \
  apps/cavaco/test/cavaco/mcp_test.exs \
  apps/cavaco/test/support/mcp_echo.ts \
  apps/cavaco/test/cavaco/memory_test.exs \
  apps/cavaco/test/cavaco/checkpoint_test.exs \
  apps/cavaco/test/cavaco/script_runner_test.exs \
  apps/cavaco/test/cavaco/packages_test.exs || exit 1; done
# BC
(cd apps/cavaco && TMPDIR=$(mktemp -d) mix test --only mcp_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | handshake, list and call succeed; the process is gone after stop |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `apps/cavaco/lib/cavaco/mcp.ex`
- `apps/cavaco/lib/cavaco/tools.ex`
- `apps/cavaco/test/cavaco/mcp_test.exs`
- `apps/cavaco/test/support/mcp_echo.ts`
- `apps/cavaco/lib/cavaco/memory.ex`
- `apps/cavaco/lib/cavaco/checkpoint.ex`
- `apps/cavaco/lib/cavaco/script_runner.ex`
- `apps/cavaco/lib/cavaco/packages.ex`
- `apps/cavaco/test/cavaco/memory_test.exs`
- `apps/cavaco/test/cavaco/checkpoint_test.exs`
- `apps/cavaco/test/cavaco/script_runner_test.exs`
- `apps/cavaco/test/cavaco/packages_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S03:AC-n`. |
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
