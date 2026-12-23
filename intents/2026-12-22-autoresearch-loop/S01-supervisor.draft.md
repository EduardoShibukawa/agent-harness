---
kind: draft
spec: AH-I011-S01
updated: 2026-12-22
---

# DRAFT of AH-I011-S01

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Schema, its pytest, fixture repo, candidates and invalid contracts | AC-8, data for AC-1 to AC-6 | ~150 | cloud | — |
| 2 | `hkit-core::autoresearch`: contract parse and validation, scope verdict, paired decision, ledger row, unit tests | AC-7 | ~250 | cloud | 1 |
| 3 | `hkit autoresearch check` and `run`: disposable tree, patch apply, gates, alternating bench, keep or reset, outputs | AC-1, AC-2, AC-4, AC-5, BC-1 | ~280 | cloud | 2 |
| 4 | Process-group kill on budget, job budget, contract re-hash per iteration, `stdout.log` | AC-3, AC-6, BC-1 | ~150 | cloud | 3 |
