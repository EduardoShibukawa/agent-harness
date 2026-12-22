---
kind: draft
spec: AH-I004-S10
updated: 2026-12-22
---

# DRAFT of AH-I004-S10

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Review model, diff and stage wiring | AC-1 to AC-3 | ~300 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/plan/review.ex`, `projects/orchestrator/lib/workshop/plan/annotations.ex`, `projects/orchestrator/lib/workshop/server/review.ex`, `projects/orchestrator/lib/workshop/pipeline/stages.ex`, `projects/orchestrator/test/workshop/plan_review_test.exs`, `projects/orchestrator/test/workshop/diagrams_test.exs`, `projects/orchestrator/test/workshop/pipeline/stages_test.exs`
