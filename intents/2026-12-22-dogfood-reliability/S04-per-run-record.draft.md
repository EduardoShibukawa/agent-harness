---
kind: draft
spec: AH-I002-S04
updated: 2026-12-22
---

# DRAFT of AH-I002-S04

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Record writer, schema and wiring | AC-1 to AC-4 | ~270 | cloud | AH-I002-S03 `done` |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/goal/run_record.ex`, `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`, `schemas/goal_run.schema.json`, `projects/orchestrator/test/workshop/goal/run_record_test.exs`, `AGENTS.md`

Task 2 is a check, not a slice. The SPEC itself starts after AH-I002-S03 is `done`.
