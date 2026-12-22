---
kind: draft
spec: AH-I002-S02
updated: 2026-12-22
---

# DRAFT of AH-I002-S02

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | ExUnit isolation in both Mix apps | AC-1, AC-2 | ~180 | cloud | — |
| 2 | Shared environment guard for `hkit-cli` tests | AC-3 | ~220 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/test/test_helper.exs`, `projects/orchestrator/test/workshop/isolation_test.exs`, `projects/orchestrator/test/workshop/intent/workflow_test.exs`, `projects/orchestrator/test/workshop/harness/hkit_test.exs`, `apps/cavaco/test/test_helper.exs`, `apps/cavaco/test/cavaco/isolation_test.exs`
- **2:** `crates/hkit-cli/src/test_env.rs`, `crates/hkit-cli/src/main.rs`, `crates/hkit-cli/src/end_gate_tests.rs`, `crates/hkit-cli/src/stop_quality_tests.rs`
