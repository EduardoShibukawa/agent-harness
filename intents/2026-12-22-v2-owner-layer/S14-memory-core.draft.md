---
kind: draft
spec: AH-I004-S14
updated: 2026-12-22
---

# DRAFT of AH-I004-S14

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Storage safety, bundle errors, stray lines | AC-1, AC-2 | ~270 | cloud | — |
| 2 | Scopes, roots and compaction | AC-3, AC-4 | ~260 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/memory/storage.ex`, `projects/orchestrator/lib/workshop/memory/bundle.ex`, `projects/orchestrator/lib/workshop/memory.ex`, `projects/orchestrator/lib/workshop/memory/export.ex`, `projects/orchestrator/lib/workshop/memory/promotion.ex`, `projects/orchestrator/lib/workshop/memory/retention.ex`, `projects/orchestrator/lib/workshop/decision/model.ex`, `projects/orchestrator/test/workshop/memory/storage_test.exs`
- **2:** `projects/orchestrator/lib/workshop/memory/scopes.ex`, `projects/orchestrator/lib/workshop/memory/session.ex`, `projects/orchestrator/test/workshop/memory/scopes_test.exs`, `projects/orchestrator/test/workshop/memory/session_test.exs`
