---
kind: spec
id: AH-I004-S14
intent: AH-I004
milestone: C6
title: "Memory works across sessions and scopes (H78 T01, T02, T03)"
state: draft
priority: 3
depends_on: [AH-I004-S02]
needs_mac: false
draft: S14-memory-core.draft.md
source: docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I004-S14 — Memory works across sessions and scopes (H78 T01, T02, T03)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H78-memory-and-okf-knowledge`](../../docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Memory code was merged without a test.

## Current state (evidence)

- No test covers `Workshop.Memory.*`; seven of its files end with a stray `EOF` line.
- Bundles are written without redaction, and an id with `../` can leave the memory folder.
- All scopes share one root, so user memory is not shared between repos.

## Scope

In:
- Safe ids, redaction before write, and errors on malformed bundles.
- Separate project and user roots with precedence session, project, user.
- Compaction keeps contract, decision and task memory.

Out:
- A database backend.

## Done when

- [ ] **AC-1** Write and read give the same bundle; a malformed one is an error; an id cannot leave the root.
- [ ] **AC-2** A planted secret never reaches disk.
- [ ] **AC-3** Precedence holds and user memory is visible from two repos.
- [ ] **AC-4** Compaction never drops required memory.
- [ ] **BC** Boundary check: two OS processes in two temporary repos share user memory.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/storage_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/storage_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/scopes_test.exs)
# AC-4
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/memory/session_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I004-S14:AC-$n" -- \
  projects/orchestrator/test/workshop/memory/storage_test.exs \
  projects/orchestrator/test/workshop/memory/scopes_test.exs \
  projects/orchestrator/test/workshop/memory/session_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only memory_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the second process reads what the first wrote; project memory stays separate |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/memory/storage.ex`
- `projects/orchestrator/lib/workshop/memory/bundle.ex`
- `projects/orchestrator/lib/workshop/memory.ex`
- `projects/orchestrator/lib/workshop/memory/export.ex`
- `projects/orchestrator/lib/workshop/memory/promotion.ex`
- `projects/orchestrator/lib/workshop/memory/retention.ex`
- `projects/orchestrator/lib/workshop/decision/model.ex`
- `projects/orchestrator/test/workshop/memory/storage_test.exs`
- `projects/orchestrator/lib/workshop/memory/scopes.ex`
- `projects/orchestrator/lib/workshop/memory/session.ex`
- `projects/orchestrator/test/workshop/memory/scopes_test.exs`
- `projects/orchestrator/test/workshop/memory/session_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S14:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Tests set the user root to a temporary folder; the real home is never touched.
- Revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
