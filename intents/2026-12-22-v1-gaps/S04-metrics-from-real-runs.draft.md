---
kind: draft
spec: AH-I003-S04
updated: 2026-12-22
---

# DRAFT of AH-I003-S04

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Source readers and tests | AC-1 to AC-3 | ~280 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/metrics/sources.ex`, `projects/orchestrator/lib/workshop/metrics/projection.ex`, `projects/orchestrator/lib/mix/tasks/workshop.metrics.ex`, `projects/orchestrator/test/workshop/metrics/sources_test.exs`, `projects/orchestrator/test/workshop/metrics/projection_test.exs`
