---
kind: spec
id: AH-I004-S07
intent: AH-I004
milestone: C3
title: "Every stage leaves an event and a metric (H74 T05)"
state: draft
priority: 2
depends_on: [AH-I004-S06, AH-I003-S04]
needs_mac: false
draft: S07-workshop-observability.draft.md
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

# AH-I004-S07 — Every stage leaves an event and a metric (H74 T05)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H74-workshop-v2-owner-layer`](../../docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Without this, S08, S12 and S13 have no data.

## Current state (evidence)

- `Workshop.Observability.emit/1` drops the event; `Observability.Metrics.recompute/1` returns its input.

## Scope

In:
- Events for stage, model, tool, judge, verifier and baseline, redacted before the write.
- Metrics go into the existing dictionary and projection; the stub metrics module is deleted.

Out:
- A dashboard or collector.

## Done when

- [ ] **AC-1** Each stage run leaves an event with a trace id; an event without one is refused.
- [ ] **AC-2** A planted secret never reaches the event log or the export.
- [ ] **AC-3** Judge, escalation, retry and baseline metrics are recomputed from events.
- [ ] **BC** Boundary check: a real pipeline run, then `mix workshop.metrics --json` from the files alone.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/observability_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/observability_test.exs test/workshop/state/redactor_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/metrics/projection_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I004-S07:AC-$n" -- \
  projects/orchestrator/test/workshop/observability_test.exs \
  projects/orchestrator/test/workshop/metrics/projection_test.exs \
  projects/orchestrator/test/workshop/state/redactor_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only observability_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | both give the same numbers and one trace id |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/observability.ex`
- `projects/orchestrator/lib/workshop/observability/metrics.ex`
- `projects/orchestrator/lib/workshop/metrics/dictionary.ex`
- `projects/orchestrator/test/workshop/observability_test.exs`
- `projects/orchestrator/test/workshop/metrics/projection_test.exs`
- `projects/orchestrator/test/workshop/state/redactor_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I004-S07:AC-n`. |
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
