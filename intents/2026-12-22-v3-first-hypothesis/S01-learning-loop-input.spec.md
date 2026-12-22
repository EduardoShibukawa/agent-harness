---
kind: spec
id: AH-I005-S01
intent: AH-I005
milestone: D1
title: "Self-improvement reads our real runs"
state: draft
priority: 2
depends_on: [AH-I002-S04]
needs_mac: true
draft: S01-learning-loop-input.draft.md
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

# AH-I005-S01 — Self-improvement reads our real runs

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

The loop cannot learn from runs it does not see.

## Current state (evidence)

- `harness/self_improve.py` and `harness/eval.py` need `verdict.json` and `trace.otlp.json` in a folder per run; the goal record of AH-I002-S04 is JSON lines.
- On 2026-12-22 `mise run self-improve-once` exited 0 with zero runs.

## Scope

In:
- Convert goal run records into the run folders the loop reads, once per run id.
- Zero usable runs is a non-zero exit with a reason.
- Failure patterns by error kind and by turns to green.

Out:
- The Medallion path, which is blocked inside agent sandboxes (see the INTENT question).

## Done when

- [ ] **AC-1** Each record gives one run folder; a second import adds none.
- [ ] **AC-2** With no usable run the command fails and says why.
- [ ] **AC-3** Missing tokens are reported as missing, never as 0.
- [ ] **BC** Boundary check: the loop runs on records from real goal runs.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(TMPDIR=$(mktemp -d) uv run pytest -q harness/tests/test_goal_runs_import.py)
# AC-2
(TMPDIR=$(mktemp -d) uv run pytest -q harness/tests/test_goal_runs_import.py)
# AC-3
(TMPDIR=$(mktemp -d) uv run pytest -q harness/tests/test_goal_runs_import.py)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I005-S01:AC-$n" -- \
  harness/tests/test_goal_runs_import.py \
  harness/tests/test_goal_runs_real.py || exit 1; done
# BC
(GOAL_RUNS_REAL=1 uv run pytest -q harness/tests/test_goal_runs_real.py)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | mac | at least 5 real runs are counted, and the report names their run ids |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `harness/goal_runs_import.py`
- `harness/self_improve.py`
- `harness/tests/test_goal_runs_import.py`
- `harness/tests/test_goal_runs_real.py`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I005-S01:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A wrong mapping would teach the wrong lesson: the import keeps the source record hash.
- Revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
