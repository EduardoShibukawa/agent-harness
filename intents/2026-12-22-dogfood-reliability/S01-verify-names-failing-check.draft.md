---
kind: draft
spec: AH-I002-S01
updated: 2026-12-22
---

# DRAFT of AH-I002-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

The work starts from branch `dogfood/a8-failing-names` at `db2810d0` (see "Existing implementation" in the SPEC). Each slice takes its part of that commit onto `spec/ah-i002-s01`, resolves the two known conflicts with `main`, and closes the gaps listed in the SPEC.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Parser, masking, receipt field and schema: take the A8 parser, split its tests into one `failing_names_from_<format>` per format, add masking, stop the compiler pattern from listing assertion headers | AC-1, AC-4, AC-5 | ~250 | cloud | — |
| 2 | Verify, output and stop gate use the names: take the A8 wiring, rename the tests to the verifier's names, bring `run_baseline` to the stop-quality limit | AC-2, AC-3 | ~260 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `crates/hkit-core/src/failing_checks.rs`, `crates/hkit-core/src/lib.rs`, `crates/hkit-core/src/hooks_tests.rs`, `schemas/evidence_receipt.schema.json`, `crates/hkit-core/src/feature_catalog.json`, `crates/hkit-cli/src/baseline_tests.rs`, `crates/hkit-cli/src/run_tests.rs`, and the receipt constructors in `crates/hkit-cli/src/verify.rs` and `crates/hkit-cli/src/baseline.rs` (empty field, so the workspace compiles)
- **2:** `crates/hkit-core/src/output.rs`, `crates/hkit-core/src/hooks.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_stacks.rs`, `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/baseline.rs`, `crates/hkit-cli/src/end_gate.rs`, `crates/hkit-cli/src/end_gate_tests.rs`

Task 3 is a check, not a slice. Commits use the executor's real git identity and name `db2810d0` as their source in the message; the A8 commit's `Test` author is not kept.
