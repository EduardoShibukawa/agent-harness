---
kind: draft
spec: AH-I003-S02
updated: 2026-12-22
---

# DRAFT of AH-I003-S02

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Journey check and tests | AC-1, AC-2 | ~200 | cloud | — |
| 2 | Browser capture, dependency group and tests | AC-3 | ~130 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `data-ml/src/hkit_data/verify_ui_journey.py`, `data-ml/tests/test_verify_ui_journey.py`
- **2:** `data-ml/src/hkit_data/verify_ui_journey.py`, `data-ml/tests/test_verify_ui_journey.py`, `data-ml/pyproject.toml`, `data-ml/uv.lock`

Task 3 is a check, not a slice.
