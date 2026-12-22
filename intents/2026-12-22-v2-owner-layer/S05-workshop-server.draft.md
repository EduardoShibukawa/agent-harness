---
kind: draft
spec: AH-I004-S05
updated: 2026-12-22
---

# DRAFT of AH-I004-S05

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Supervision, peer check, errors | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Task methods and thin client | AC-1 | ~240 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/server.ex`, `projects/orchestrator/lib/workshop/protocol.ex`, `projects/orchestrator/lib/workshop/application.ex`, `projects/orchestrator/test/workshop/server_test.exs`, `projects/orchestrator/test/workshop/server_auth_test.exs`
- **2:** `projects/orchestrator/lib/workshop/server/tasks.ex`, `projects/orchestrator/lib/mix/tasks/workshop.channel.ex`, `projects/orchestrator/test/workshop/server_test.exs`
