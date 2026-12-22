---
kind: draft
spec: AH-I004-S13
updated: 2026-12-22
---

# DRAFT of AH-I004-S13

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Dataset and classifier | AC-1, AC-2 | ~290 | cloud | — |
| 2 | Promotion and rollback | AC-3 | ~200 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/decision/dataset.ex`, `projects/orchestrator/lib/workshop/decision/classifier.ex`, `projects/orchestrator/test/workshop/decision/dataset_test.exs`, `projects/orchestrator/test/workshop/decision/classifier_test.exs`
- **2:** `projects/orchestrator/lib/workshop/decision/promotion.ex`, `projects/orchestrator/test/workshop/decision/promotion_test.exs`
