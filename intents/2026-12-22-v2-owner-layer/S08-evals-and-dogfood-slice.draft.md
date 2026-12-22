---
kind: draft
spec: AH-I004-S08
updated: 2026-12-22
---

# DRAFT of AH-I004-S08

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Dataset decision and slice | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/eval/dataset.ex`, `projects/orchestrator/lib/workshop/dogfood/slice.ex`, `projects/orchestrator/test/workshop/eval/dataset_test.exs`, `projects/orchestrator/test/workshop/dogfood_slice_test.exs`
