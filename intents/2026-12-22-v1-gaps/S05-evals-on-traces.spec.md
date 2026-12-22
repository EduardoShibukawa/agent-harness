---
kind: spec
id: AH-I003-S05
intent: AH-I003
milestone: B2
title: "Failed runs become eval cases on their trace (H63 T05, T06)"
state: draft
priority: 3
depends_on: [AH-I003-S04]
needs_mac: false
draft: S05-evals-on-traces.draft.md
source: docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S05 — Failed runs become eval cases on their trace (H63 T05, T06)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H63-observability-traces-and-metrics`](../../docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

A failure we saw once should become a case we can replay.

## Current state (evidence)

- `Workshop.Eval.Recorder` has `attach/2`, `dataset_case/2` and `mine/2` with tests; `attach/2` has no caller in `lib/`.

## Scope

In:
- When an eval run ends, attach the result to its trace; a failed one writes a redacted case.
- Assert full span completeness in the demo trace.

Out:
- New event types.

## Done when

- [ ] **AC-1** A failed eval leaves one redacted case linked to a valid trace id.
- [ ] **AC-2** A planted secret never reaches the case.
- [ ] **AC-3** The demo trace has every expected span, linked.
- [ ] **BC** Boundary check: a real `mix workshop.eval` run with a failing task.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/eval/attach_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/eval/attach_test.exs test/workshop/eval/recorder_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/demo_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S05:AC-$n" -- \
  projects/orchestrator/test/workshop/eval/attach_test.exs \
  projects/orchestrator/test/workshop/demo_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only eval_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | case and trace share one id |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 240 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/eval/runner.ex`
- `projects/orchestrator/lib/workshop/eval/recorder.ex`
- `projects/orchestrator/test/workshop/eval/attach_test.exs`
- `projects/orchestrator/test/workshop/demo_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S05:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
