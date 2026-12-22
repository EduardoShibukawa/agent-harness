---
kind: draft
spec: AH-I002-S06
updated: 2026-12-22
---

# DRAFT of AH-I002-S06

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Error results, empty answer, caller and live test | AC-1 to AC-3 | ~230 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `apps/cavaco/lib/cavaco/loop.ex`, `apps/cavaco/lib/cavaco/provider.ex`, `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`, `apps/cavaco/test/cavaco/loop_test.exs`, `apps/cavaco/test/cavaco/provider_test.exs`, `apps/cavaco/test/cavaco/live_auth_test.exs`, `projects/orchestrator/test/workshop/demo_test.exs`
