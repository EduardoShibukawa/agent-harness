---
kind: draft
spec: AH-I002-S05
updated: 2026-12-22
---

# DRAFT of AH-I002-S05

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Fallback policy (pure), health check and wiring | AC-1 to AC-3 | ~280 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/goal/fallback.ex`, `projects/orchestrator/lib/workshop/goal/run_record.ex`, `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`, `projects/orchestrator/test/workshop/goal/fallback_test.exs`, `projects/orchestrator/test/workshop/goal/run_record_test.exs`
