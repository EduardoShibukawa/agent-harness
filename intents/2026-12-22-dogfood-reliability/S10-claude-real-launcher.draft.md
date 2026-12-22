---
kind: draft
spec: AH-I002-S10
updated: 2026-12-22
---

# DRAFT of AH-I002-S10

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Launcher, doctor probe and tests | AC-1 to AC-3 | ~240 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `crates/hkit-cli/src/agent_shim_launcher.rs`, `crates/hkit-cli/src/agent_shim.rs`, `crates/hkit-cli/src/agent_shim_tests.rs`, `scripts/install_user_claude.test.ts`
