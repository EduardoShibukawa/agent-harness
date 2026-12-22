---
kind: draft
spec: AH-I003-S03
updated: 2026-12-22
---

# DRAFT of AH-I003-S03

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Close the fail-open cases and the `AcVerifier` crash | AC-4, AC-5 | ~130 | cloud | — |
| 2 | Evidence directory, `--collect`, `--dod` and tests | AC-1 to AC-3 | ~280 | cloud | 1 |
| 3 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/verify/dod_gate.ex`, `projects/orchestrator/lib/workshop/verify/ac_verifier.ex`, `projects/orchestrator/lib/mix/tasks/workshop.gate.ex`, `projects/orchestrator/test/workshop/verify/dod_gate_test.exs`, `projects/orchestrator/test/workshop/verify/ac_verifier_test.exs`
- **2:** `projects/orchestrator/lib/workshop/verify/dod_evidence.ex`, `projects/orchestrator/lib/mix/tasks/workshop.gate.ex`, `projects/orchestrator/test/workshop/verify/dod_evidence_test.exs`, `docs/reference/workshop/mix.md`

Task 3 is a check, not a slice.
