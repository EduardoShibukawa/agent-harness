---
kind: draft
spec: AH-I002-S09
updated: 2026-12-22
---

# DRAFT of AH-I002-S09

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Reference from the merge-base, used by the ratchet, with tests | AC-1, AC-2, AC-3, AC-6 | ~280 | cloud | AH-I002-S01 |
| 2 | Stale `main`, scope change and hints | AC-4, AC-5, AC-7 | ~150 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `crates/hkit-cli/src/ratchet_base.rs`, `crates/hkit-cli/src/ratchet_base_tests.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/main.rs`
- **2:** `crates/hkit-cli/src/ratchet_base.rs`, `crates/hkit-cli/src/ratchet_base_tests.rs`, `crates/hkit-core/src/verify.rs`

Task 3 is a check, not a slice.
