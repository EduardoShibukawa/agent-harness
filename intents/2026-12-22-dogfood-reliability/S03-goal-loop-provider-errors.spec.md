---
kind: spec
id: AH-I002-S03
intent: AH-I002
milestone: A2
title: "The goal loop reports the real provider error"
state: draft
priority: 1
depends_on: [AH-I002-S02, AH-I001-S01]
needs_mac: false
draft: S03-goal-loop-provider-errors.draft.md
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

# AH-I002-S03 — The goal loop reports the real provider error

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

An auth, quota or network failure must not look like a silent model. This unblocks fallback (S05) and honest run records (S04). Queue item A1/D9.

## Current state (evidence)

- `curl_args` in `lib/workshop/agent.ex` never asks curl for the HTTP status, so a rejected key ends as `no final answer`.
- The unmerged branch `dogfood/d9-goal-errors` (`dea5b801`) classifies errors but reads the status from the first line, which real curl never prints: a bogus key becomes `transport`, not `auth`.
- The fake curls in its tests print an invented format, so the tests passed while the real call failed.
- PR #72 (AH-I001-S01) changes the same two files (token usage, fast failure without a local model, full model name for credentials). This SPEC starts after it and does not repeat it.

## Scope

In:
- Ask curl for the status with `-w` and read it from the last line; fall back to an integer `error.code` in the body.
- Classify `auth`, `rate_limit`, `transport`, `http` and `no_answer`; store `kind`, `status` and `turn` in `goal.json`.
- Fakes print the body first and the status last, like real curl.

Out:
- Provider fallback (S05).
- Token usage and the local-model health check (AH-I001-S01).

## Done when

- [ ] **AC-1** A 401 body followed by the status gives `kind: auth`; 429 gives `rate_limit`; a refused connection gives `transport`.
- [ ] **AC-2** `goal.json` keeps kind, status and turn for each error, without the key.
- [ ] **AC-3** An auth error stops the goal at once instead of spending another turn.
- [ ] **BC** Boundary check: a real request to the provider with an invalid key.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/agent_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal_errors_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal_errors_test.exs) && (cd projects/orchestrator && mix test --only scenario)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S03:AC-$n" -- \
  projects/orchestrator/test/workshop/agent_test.exs \
  projects/orchestrator/test/workshop/goal_errors_test.exs || exit 1; done
# BC
D=$(mktemp -d); (cd projects/orchestrator && ! OPENAI_API_KEY=invalid mix workshop.goal --workdir "$D" --model openai/gpt-4o-mini --max-turns 1 --goal hi); jq -e '.metrics.errors[0].kind == "auth"' "$D/.storage/goal.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | `goal.json` says `auth`; no real key is needed |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/agent.ex`
- `projects/orchestrator/lib/workshop/goal.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `projects/orchestrator/test/workshop/agent_test.exs`
- `projects/orchestrator/test/workshop/goal_errors_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S03:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Error text can echo a key: redact before writing.
- Revert restores today's generic message.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
