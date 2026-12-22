---
kind: draft
spec: AH-I002-S01
updated: 2026-12-22
---

# DRAFT of AH-I002-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Parser, receipt field and schema | AC-1, AC-4 | ~250 | cloud | — |
| 2 | Verify, output and stop gate use the names; real-binary test | AC-2, AC-3 | ~260 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `crates/hkit-core/src/failing_checks.rs`, `crates/hkit-core/src/lib.rs`, `crates/hkit-core/src/hooks_tests.rs`, `schemas/evidence_receipt.schema.json`
- **2:** `crates/hkit-core/src/output.rs`, `crates/hkit-core/src/hooks.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_stacks.rs`, `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/baseline.rs`, `crates/hkit-cli/src/end_gate.rs`, `crates/hkit-cli/src/end_gate_tests.rs`, `scripts/verify_failing_names.test.ts`
