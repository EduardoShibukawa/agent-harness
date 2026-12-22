---
kind: draft
spec: AH-I002-S03
updated: 2026-12-22
---

# DRAFT of AH-I002-S03

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

Written fresh on `main`. Branch `dogfood/d9-goal-errors` (`dea5b801`) is a reference for ideas only; its gaps are listed in the SPEC under "Existing implementation".

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Status capture, classification and passing the error through the agent loop | AC-1 | ~230 | cloud | AH-I002-S02 and AH-I001-S01 `done` |
| 2 | `goal.json` fields, stop on auth, and tests that restore the environment | AC-2, AC-3, AC-4 | ~180 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/agent.ex`, `projects/orchestrator/test/workshop/agent_errors_test.exs`
- **2:** `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`, `projects/orchestrator/test/workshop/goal_errors_test.exs`, `projects/orchestrator/test/workshop/env_restored_test.exs`

Task 3 is a check, not a slice. The SPEC itself starts after AH-I002-S02 and AH-I001-S01 are `done`.
