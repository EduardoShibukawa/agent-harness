---
kind: draft
spec: AH-I002-S05
updated: 2026-12-22
---

# DRAFT of AH-I002-S05

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Fallback policy (pure), `probe/2` and key per provider | AC-2, AC-4 | ~240 | cloud | AH-I002-S03 and AH-I002-S04 `done` |
| 2 | `--fallback` in the goal loop, `switches` in the record | AC-1, AC-3 | ~220 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/goal/fallback.ex`, `projects/orchestrator/lib/workshop/agent.ex`, `projects/orchestrator/test/workshop/goal/fallback_test.exs`
- **2:** `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`, `projects/orchestrator/lib/workshop/goal/run_record.ex`, `schemas/goal_run.schema.json`, `projects/orchestrator/test/workshop/goal/fallback_run_test.exs`

Task 3 is a check, not a slice. The SPEC itself starts after AH-I002-S03 and AH-I002-S04 are `done`.
