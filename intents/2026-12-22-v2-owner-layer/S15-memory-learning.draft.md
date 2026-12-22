---
kind: draft
spec: AH-I004-S15
updated: 2026-12-22
---

# DRAFT of AH-I004-S15

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Promotion with judge and provenance | AC-1 | ~240 | cloud | — |
| 2 | Retention and OKF export/import | AC-2, AC-3 | ~260 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/memory/promotion.ex`, `projects/orchestrator/test/workshop/memory/promotion_test.exs`
- **2:** `projects/orchestrator/lib/workshop/memory/retention.ex`, `projects/orchestrator/lib/workshop/memory/export.ex`, `projects/orchestrator/test/workshop/memory/retention_test.exs`, `projects/orchestrator/test/workshop/memory/export_test.exs`
