---
kind: draft
spec: AH-I005-S02
updated: 2026-12-22
---

# DRAFT of AH-I005-S02

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Feedback flag and tests | AC-1, AC-2 | ~180 | cloud | — |
| 2 | Runner and analysis of the A/B | AC-3, AC-4 | ~290 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/goal.ex`, `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`, `projects/orchestrator/test/workshop/goal_feedback_test.exs`, `projects/orchestrator/test/workshop/goal_test.exs`
- **2:** `scripts/goal_ab.ts`, `scripts/goal_ab.test.ts`
