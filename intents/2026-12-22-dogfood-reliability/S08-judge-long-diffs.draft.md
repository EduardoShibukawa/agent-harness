---
kind: draft
spec: AH-I002-S08
updated: 2026-12-22
---

# DRAFT of AH-I002-S08

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Chunking, combination, free-model allowlist, key handling and the `judge:cascade` task | AC-1 to AC-4 | ~260 | cloud | — |
| 2 | Live test and the manual `Judge cascade live` workflow | BC-1 test exists and is skipped only without `JUDGE_LIVE` | ~80 | cloud | 1 |
| 3 | After slices 1 and 2 merge: dispatch the workflow from `main` three times and record the runs in the PR | BC-1 passes | 0 | cloud | 2 |

## Touch files per task

- **1:** `scripts/judge_cascade.ts`, `scripts/judge_cascade.test.ts`, `mise.toml`
- **2:** `scripts/judge_cascade.live.test.ts`, `.github/workflows/judge-cascade-live.yml`

Task 3 is a check, not a slice.
