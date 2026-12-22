---
kind: draft
spec: AH-I004-S04
updated: 2026-12-22
---

# DRAFT of AH-I004-S04

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Delegate the loop | AC-1, AC-4 | ~300 | cloud | — |
| 2 | Loader with trust, hkit bridge fallback | AC-2, AC-3 | ~270 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/agent.ex`, `projects/orchestrator/lib/workshop/agent/cavaco.ex`, `projects/orchestrator/test/workshop/agent_cavaco_test.exs`, `projects/orchestrator/test/workshop/agent_test.exs`
- **2:** `projects/orchestrator/lib/workshop/extensions.ex`, `projects/orchestrator/lib/workshop/extensions/loader.ex`, `projects/orchestrator/lib/workshop/harness/hkit.ex`, `projects/orchestrator/test/workshop/extensions_loader_test.exs`, `projects/orchestrator/test/workshop/hkit_bridge_test.exs`
