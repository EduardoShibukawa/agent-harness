---
kind: spec
id: AH-I002-S05
intent: AH-I002
milestone: A2
title: "Provider health check and automatic fallback"
state: draft
priority: 2
depends_on: [AH-I002-S03, AH-I002-S04]
needs_mac: false
draft: S05-provider-health-fallback.draft.md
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

# AH-I002-S05 — Provider health check and automatic fallback

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Free providers failed several times in one night and each run died with them (queue item A4).

## Current state (evidence)

- Runs hit 429, 404 and exhausted quotas; a person switched the model by hand each time.
- There is no fallback in `workshop.goal`; PR #72 only checks the local model on the Mac runner.

## Scope

In:
- An ordered `--fallback` model list, given by the caller.
- A bounded health check before the first turn, and a switch on `auth`, `rate_limit` or `transport`; each switch goes to the run record.

Out:
- Choosing models by task size (AH-I004-S12).
- Paid models: the list is explicit and has no default.

## Done when

- [ ] **AC-1** With the first provider down, the run continues on the second and keeps the conversation.
- [ ] **AC-2** With every provider down, the run stops in seconds and names each failure.
- [ ] **AC-3** The record lists each switch with its error kind; without `--fallback` behaviour does not change.
- [ ] **BC** Boundary check: a real run whose providers all reject the key reports two providers.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/fallback_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/fallback_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/fallback_test.exs test/workshop/goal/run_record_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S05:AC-$n" -- \
  projects/orchestrator/test/workshop/goal/fallback_test.exs \
  projects/orchestrator/test/workshop/goal/run_record_test.exs || exit 1; done
# BC
D=$(mktemp -d); (cd projects/orchestrator && ! OPENAI_API_KEY=invalid mix workshop.goal --workdir "$D" --model openai/gpt-4o-mini --fallback openrouter/openai/gpt-4o-mini --max-turns 1 --goal hi); jq -e '[.metrics.errors[].kind] == ["auth","auth"]' "$D/.storage/goal.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | both providers tried and named |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/goal/fallback.ex`
- `projects/orchestrator/lib/workshop/goal/run_record.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `projects/orchestrator/test/workshop/goal/fallback_test.exs`
- `projects/orchestrator/test/workshop/goal/run_record_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S05:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A weaker fallback model can undo progress: the switch keeps the verifier as judge and is recorded.
- Remove `--fallback` to turn it off.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Which fallback list may the executor use? | (a) free models only, in an order you give; (b) free models, then a paid one with a limit; (c) no default list | (c) now: the caller passes the list, and you add a default once S04 has data | | |
