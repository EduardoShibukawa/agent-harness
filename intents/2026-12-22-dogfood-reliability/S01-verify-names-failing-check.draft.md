---
kind: draft
spec: AH-I002-S01
updated: 2026-12-22
---

# DRAFT of AH-I002-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Parser, masking, receipt field and schema | AC-1, AC-4, AC-5 | ~250 | cloud | — |
| 2 | Verify, output and stop gate use the names | AC-2, AC-3 | ~260 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `crates/hkit-core/src/failing_checks.rs`, `crates/hkit-core/src/lib.rs`, `crates/hkit-core/src/hooks_tests.rs`, `schemas/evidence_receipt.schema.json`, `crates/hkit-core/src/feature_catalog.json`, `crates/hkit-cli/src/baseline_tests.rs`, `crates/hkit-cli/src/run_tests.rs`, and the receipt constructors in `crates/hkit-cli/src/verify.rs` and `crates/hkit-cli/src/baseline.rs` (empty field, so the workspace compiles)
- **2:** `crates/hkit-core/src/output.rs`, `crates/hkit-core/src/hooks.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_stacks.rs`, `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/baseline.rs`, `crates/hkit-cli/src/end_gate.rs`, `crates/hkit-cli/src/end_gate_tests.rs`

Task 3 is a check, not a slice. The branch `dogfood/a8-failing-names` may be reused slice by slice.
