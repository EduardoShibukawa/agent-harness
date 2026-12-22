---
kind: draft
spec: AH-I002-S09
updated: 2026-12-22
---

# DRAFT of AH-I002-S09

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Merge-base metrics, cache and tests | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `crates/hkit-cli/src/ratchet_base.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/main.rs`, `crates/hkit-cli/src/verify_tests.rs`, `scripts/ratchet_merge_base.test.ts`
