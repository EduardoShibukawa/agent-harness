---
kind: draft
spec: AH-I004-S07
updated: 2026-12-22
---

# DRAFT of AH-I004-S07

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Event sink, export and metrics | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/observability.ex`, `projects/orchestrator/lib/workshop/observability/metrics.ex`, `projects/orchestrator/lib/workshop/metrics/dictionary.ex`, `projects/orchestrator/test/workshop/observability_test.exs`, `projects/orchestrator/test/workshop/metrics/projection_test.exs`, `projects/orchestrator/test/workshop/state/redactor_test.exs`
