---
kind: draft
spec: AH-I003-S06
updated: 2026-12-22
---

# DRAFT of AH-I003-S06

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Decision module and tests | AC-1 to AC-3 | ~270 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/state/decisions.ex`, `projects/orchestrator/lib/workshop/state/event_log.ex`, `projects/orchestrator/test/workshop/state/decisions_test.exs`, `projects/orchestrator/test/workshop/state/event_log_test.exs`
