---
kind: draft
spec: AH-I004-S09
updated: 2026-12-22
---

# DRAFT of AH-I004-S09

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Intake identity, hash, redaction | AC-1, AC-2 | ~290 | cloud | — |
| 2 | Durable inbox and routing | AC-3 | ~280 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/intake/align.ex`, `projects/orchestrator/lib/workshop/intake/queue.ex`, `projects/orchestrator/lib/workshop/server/intake.ex`, `projects/orchestrator/lib/workshop/server.ex`, `projects/orchestrator/test/workshop/intake_test.exs`
- **2:** `projects/orchestrator/lib/workshop/inbox.ex`, `projects/orchestrator/lib/workshop/inbox/store.ex`, `projects/orchestrator/lib/workshop/server/inbox.ex`, `projects/orchestrator/test/workshop/inbox_test.exs`
