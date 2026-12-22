---
kind: draft
spec: AH-I002-S02
updated: 2026-12-22
---

# DRAFT of AH-I002-S02

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | ExUnit isolation in both Mix apps | AC-1, AC-2 | ~200 | cloud | — |
| 2 | Poison-tolerant `env_guard()` on the existing `ENV_LOCK` | AC-3 | ~50 | cloud | — |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1, 2 |

## Touch files per task

- **1:** `projects/orchestrator/test/test_helper.exs`, `projects/orchestrator/test/workshop/isolation_test.exs`, `projects/orchestrator/test/workshop/intent/workflow_test.exs`, `projects/orchestrator/test/workshop/agent_live_test.exs`, `apps/cavaco/test/test_helper.exs`, `apps/cavaco/test/cavaco/isolation_test.exs`
- **2:** `crates/hkit-cli/src/main_tests.rs`, `crates/hkit-cli/src/stop_quality_tests.rs`, `crates/hkit-cli/src/mutation_tests.rs`

Task 3 is a check, not a slice. Tasks 1 and 2 are independent. Before task 1, check PR #80 (it edits `agent_live_test.exs`): start from a `main` that has it, or rebase when it merges.
