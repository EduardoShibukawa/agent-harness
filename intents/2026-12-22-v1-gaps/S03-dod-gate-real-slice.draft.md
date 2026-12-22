---
kind: draft
spec: AH-I003-S03
updated: 2026-12-22
---

# DRAFT of AH-I003-S03

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Evidence builder, CLI flag and tests | AC-1 to AC-3 | ~260 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/verify/dod_evidence.ex`, `projects/orchestrator/lib/mix/tasks/workshop.gate.ex`, `projects/orchestrator/test/workshop/verify/dod_evidence_test.exs`
