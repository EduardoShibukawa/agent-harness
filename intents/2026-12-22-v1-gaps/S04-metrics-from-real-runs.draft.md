---
kind: draft
spec: AH-I003-S04
updated: 2026-12-22
---

# DRAFT of AH-I003-S04

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Three metrics, `source` and `reason` in each record | AC-3 | ~150 | cloud | — |
| 2 | Source reader, options of the mix task and tests | AC-1, AC-2, AC-4 | ~230 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/metrics/projection.ex`, `projects/orchestrator/lib/workshop/metrics/dictionary.ex`, `projects/orchestrator/test/workshop/metrics/projection_test.exs`, `projects/orchestrator/test/workshop/channel/observe_test.exs`, `docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md`
- **2:** `projects/orchestrator/lib/workshop/metrics/sources.ex`, `projects/orchestrator/lib/workshop/metrics/projection.ex`, `projects/orchestrator/lib/mix/tasks/workshop.metrics.ex`, `projects/orchestrator/test/workshop/metrics/sources_test.exs`, `docs/reference/workshop/mix.md`

Task 3 is a check, not a slice.
