---
kind: draft
spec: AH-I004-S03
updated: 2026-12-22
---

# DRAFT of AH-I004-S03

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | MCP client | AC-1 | ~280 | cloud | — |
| 2 | Memory, checkpoint, scripts, packages | AC-2, AC-3 | ~280 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `apps/cavaco/lib/cavaco/mcp.ex`, `apps/cavaco/lib/cavaco/tools.ex`, `apps/cavaco/test/cavaco/mcp_test.exs`, `apps/cavaco/test/support/mcp_echo.ts`
- **2:** `apps/cavaco/lib/cavaco/memory.ex`, `apps/cavaco/lib/cavaco/checkpoint.ex`, `apps/cavaco/lib/cavaco/script_runner.ex`, `apps/cavaco/lib/cavaco/packages.ex`, `apps/cavaco/test/cavaco/memory_test.exs`, `apps/cavaco/test/cavaco/checkpoint_test.exs`, `apps/cavaco/test/cavaco/script_runner_test.exs`, `apps/cavaco/test/cavaco/packages_test.exs`
