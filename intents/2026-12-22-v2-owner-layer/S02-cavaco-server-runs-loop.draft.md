---
kind: draft
spec: AH-I004-S02
updated: 2026-12-22
---

# DRAFT of AH-I004-S02

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Supervised run, cancel, answer | AC-1, AC-2 | ~300 | cloud | — |
| 2 | Hooks in the loop; event sink and export | AC-3, AC-4 | ~270 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `apps/cavaco/lib/cavaco/server.ex`, `apps/cavaco/lib/cavaco/server/runner.ex`, `apps/cavaco/lib/cavaco/application.ex`, `apps/cavaco/test/cavaco/server_loop_test.exs`, `apps/cavaco/test/cavaco/server_test.exs`
- **2:** `apps/cavaco/lib/cavaco/loop.ex`, `apps/cavaco/lib/cavaco/observability.ex`, `apps/cavaco/test/cavaco/loop_hooks_test.exs`, `apps/cavaco/test/cavaco/extensions_test.exs`, `apps/cavaco/test/cavaco/observability_test.exs`
