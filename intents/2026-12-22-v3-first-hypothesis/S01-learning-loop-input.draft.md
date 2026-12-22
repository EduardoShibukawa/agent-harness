---
kind: draft
spec: AH-I005-S01
updated: 2026-12-22
---

# DRAFT of AH-I005-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Importer, empty-input failure and tests | AC-1 to AC-3 | ~280 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 1 |

## Touch files per task

- **1:** `harness/goal_runs_import.py`, `harness/self_improve.py`, `harness/tests/test_goal_runs_import.py`, `harness/tests/test_goal_runs_real.py`
