---
kind: draft
spec: AH-I003-S10
updated: 2026-12-22
---

# DRAFT of AH-I003-S10

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Report links and tests | AC-1 to AC-3 | ~260 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `data-ml/src/hkit_data/evolution.py`, `data-ml/src/hkit_data/evolution_report.py`, `data-ml/tests/test_evolution_report.py`, `data-ml/tests/test_evolution_real.py`, `data-ml/tests/test_evolution.py`
