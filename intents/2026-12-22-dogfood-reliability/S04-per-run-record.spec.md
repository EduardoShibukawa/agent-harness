---
kind: spec
id: AH-I002-S04
intent: AH-I002
milestone: A2
title: "One record per goal run"
state: draft
priority: 2
depends_on: [AH-I002-S03]
needs_mac: false
draft: S04-per-run-record.draft.md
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

# AH-I002-S04 — One record per goal run

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Self-improvement reports zero runs because nothing records them (queue item D10; first input of AH-I005).

## Current state (evidence)

- `mise run self-improve-once` reads `.storage/harness/runs/<run_id>/` (`verdict.json`, `trace.otlp.json`) and finds nothing.
- After PR #72, `goal.json` holds measured tokens, but it is overwritten by the next run.

## Scope

In:
- Append one JSON line per finished run (complete, incomplete or error) to `.storage/receipts/goal_runs.jsonl`.
- Fields: run id, times, goal hash, model, provider, turns, per-turn time, tokens, verify command hash, verify exits, status, error kinds, HEAD sha.

Out:
- Goal text, prompts or model output in the record.
- The self-improvement reader (AH-I005-S01) and the `worker_result` of the Mac runner (AH-I001-S01).

## Done when

- [ ] **AC-1** Each finished run appends exactly one line that matches the schema.
- [ ] **AC-2** Complete, incomplete and error runs are all recorded; two runs give two lines.
- [ ] **AC-3** Neither goal text nor a planted secret reaches the record.
- [ ] **BC** Boundary check: a real failing run (invalid key) leaves one valid record.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/run_record_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/run_record_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/goal/run_record_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S04:AC-$n" -- \
  projects/orchestrator/test/workshop/goal/run_record_test.exs || exit 1; done
# BC
D=$(mktemp -d); (cd projects/orchestrator && ! OPENAI_API_KEY=invalid mix workshop.goal --workdir "$D" --model openai/gpt-4o-mini --max-turns 1 --goal hi); jq -es 'length == 1 and .[0].status == "error"' "$D/.storage/receipts/goal_runs.jsonl"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | one line, status `error` |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (new file in `schemas/`)**.
- 1 slice(s), the largest about 240 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/goal/run_record.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `schemas/goal_run.schema.json`
- `projects/orchestrator/test/workshop/goal/run_record_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S04:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A failed write must not fail the goal, but it is reported.
- Revert removes the file writer; old records stay readable.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
