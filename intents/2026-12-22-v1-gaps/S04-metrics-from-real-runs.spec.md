---
kind: spec
id: AH-I003-S04
intent: AH-I003
milestone: B2
title: "Metrics computed from real runs (H63 T04, T07)"
state: draft
priority: 2
depends_on: [AH-I003-S03, AH-I002-S04]
needs_mac: false
draft: S04-metrics-from-real-runs.draft.md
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

# AH-I003-S04 — Metrics computed from real runs (H63 T04, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H63-observability-traces-and-metrics`](../../docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Milestone gates need numbers that come from work we did, not from fixtures.

## Current state (evidence)

- `Workshop.Metrics.Projection` and the dictionary exist, with tests citing AC-3, AC-4, AC-6 and AC-9 of SPEC-H63.
- `mix workshop.metrics` reads the event log and traces only; receipts, goal run records and CI data are not inputs.

## Scope

In:
- Read goal run records and receipts as sources; each metric carries `definition_version` and `source_digest`.
- Report `insufficient_data` below the coverage rule.

Out:
- New dashboards or thresholds.

## Done when

- [ ] **AC-1** The same inputs give the same digest; changing one byte changes it.
- [ ] **AC-2** Below the coverage rule the metric is `insufficient_data`, never 0 or 100%.
- [ ] **AC-3** CI, risk, docs and fast-feedback metrics name their source or are `insufficient_data`.
- [ ] **BC** Boundary check: metrics from the record that a real failing goal run leaves.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/metrics/sources_test.exs)
# AC-2
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/metrics/sources_test.exs test/workshop/metrics/projection_test.exs)
# AC-3
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test test/workshop/metrics/sources_test.exs)
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I003-S04:AC-$n" -- \
  projects/orchestrator/test/workshop/metrics/sources_test.exs \
  projects/orchestrator/test/workshop/metrics/projection_test.exs || exit 1; done
# BC
(cd projects/orchestrator && TMPDIR=$(mktemp -d) mix test --only metrics_real)
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the run is counted once, with its digest |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 1 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/metrics/sources.ex`
- `projects/orchestrator/lib/workshop/metrics/projection.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.metrics.ex`
- `projects/orchestrator/test/workshop/metrics/sources_test.exs`
- `projects/orchestrator/test/workshop/metrics/projection_test.exs`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I003-S04:AC-n`. |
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
