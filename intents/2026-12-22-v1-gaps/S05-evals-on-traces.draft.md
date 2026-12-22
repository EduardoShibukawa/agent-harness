---
kind: draft
spec: AH-I003-S05
updated: 2026-12-22
---

# DRAFT of AH-I003-S05

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Wire attach and case writing | AC-1 to AC-3 | ~240 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/eval/runner.ex`, `projects/orchestrator/lib/workshop/eval/recorder.ex`, `projects/orchestrator/test/workshop/eval/attach_test.exs`, `projects/orchestrator/test/workshop/demo_test.exs`
