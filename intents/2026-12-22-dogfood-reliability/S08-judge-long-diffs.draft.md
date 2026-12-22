---
kind: draft
spec: AH-I002-S08
updated: 2026-12-22
---

# DRAFT of AH-I002-S08

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Chunking, combination, adapter and task | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | mac | 1 |

## Touch files per task

- **1:** `scripts/judge_cascade.ts`, `scripts/judge_cascade.test.ts`, `scripts/judge_cascade.live.test.ts`, `mise.toml`
