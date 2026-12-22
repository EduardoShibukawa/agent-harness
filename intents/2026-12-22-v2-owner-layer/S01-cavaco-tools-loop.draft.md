---
kind: draft
spec: AH-I004-S01
updated: 2026-12-22
---

# DRAFT of AH-I004-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Registry and built-in tools | AC-1 | ~300 | cloud | — |
| 2 | Loop: schemas, message order, results, events | AC-2, AC-3 | ~280 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `apps/cavaco/lib/cavaco/tools.ex`, `apps/cavaco/lib/cavaco/tools/files.ex`, `apps/cavaco/lib/cavaco/tools/terminal.ex`, `apps/cavaco/test/cavaco/tools_test.exs`
- **2:** `apps/cavaco/lib/cavaco/loop.ex`, `apps/cavaco/lib/cavaco/provider.ex`, `apps/cavaco/test/cavaco/loop_tools_test.exs`, `apps/cavaco/test/cavaco/loop_test.exs`, `apps/cavaco/test/cavaco/live_tools_test.exs`
