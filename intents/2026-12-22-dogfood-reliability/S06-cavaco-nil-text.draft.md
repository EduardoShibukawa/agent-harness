---
kind: draft
spec: AH-I002-S06
updated: 2026-12-22
---

# DRAFT of AH-I002-S06

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Error results, empty answer and the demo | AC-1 to AC-3 | ~230 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `apps/cavaco/lib/cavaco/loop.ex`, `apps/cavaco/test/cavaco/loop_test.exs`, `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`, `projects/orchestrator/test/workshop/demo_test.exs`

Task 2 is a check, not a slice. The SPEC has no dependency.
