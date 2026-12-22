---
kind: draft
spec: AH-I007-S04
updated: 2026-12-22
---

# DRAFT of AH-I007-S04

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | SPEC and DRAFT fixtures, red tests for the queue and the start checks | AC-1 to AC-3 tests exist and fail | ~250 | cloud | — |
| 2 | `scripts/spec_queue.ts` | AC-1 to AC-3 pass | ~260 | cloud | 1 |
| 3 | `spec-executor.yml` (dispatch and schedule), prompt file, EXECUTOR and README paragraphs; delivery 1 | AC-4 passes; PR merged | ~280 | cloud | 2, S03 and S05 done |
| 4 | Start one owner-approved SPEC by dispatch; two scheduled rounds move it | BC-1 | ~20 | cloud | 3 on `main`, Q5 token set |
| 5 | One Mac gate of that SPEC dispatched by the round | BC-2 | ~20 | mac | 4 |
| 6 | Delivery 2: llm-homelab caller; SPEC to `done` | all ACs and BCs ticked | ~80 | cloud | 5 |
