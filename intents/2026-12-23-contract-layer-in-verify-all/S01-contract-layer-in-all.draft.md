---
kind: draft
spec: AH-I013-S01
updated: 2026-12-24
---

# DRAFT of AH-I013-S01

Tasks in order. Each becomes one or more commits on the `spec/ah-i013-s01` PR; the PR repeats
this list as a checklist.

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | `horizon: V2` and an `acs:` block (D2, D3) for SPEC-H79 and SPEC-H80, plus any other finding `hkit verify --layer contract` reports on the base | AC-3 | cloud | — | 80 |
| 2 | Helper for "carries task briefs" in `layers.rs` and the `all` adoption on it; tests AC-1 and AC-2 in `layers_tests.rs`; the existing adoption test in `verify_tests.rs` stays unchanged | AC-1, AC-2 | cloud | 1 | 120 |
| 3 | SPEC-H06 adoption line names both places | AC-4 | cloud | 2 | 10 |
| 4 | Boundary check: temporary dead link commit, then its removal, on this PR; both run links in `Verification` | BC-1 | cloud | 2 | 4 |
