---
kind: draft
spec: AH-I003-S09
updated: 2026-12-22
---

# DRAFT of AH-I003-S09

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Wiring and tests | AC-1, AC-2 | ~220 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/merge/learning.ex`, `projects/orchestrator/lib/workshop/merge/failure.ex`, `projects/orchestrator/test/workshop/merge/learning_test.exs`
