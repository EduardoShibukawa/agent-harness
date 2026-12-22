---
kind: draft
spec: AH-I003-S01
updated: 2026-12-22
---

# DRAFT of AH-I003-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Runner, task and tests | AC-1 to AC-3 | ~280 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `scripts/recipe_evidence.ts`, `scripts/recipe_evidence.test.ts`, `mise.toml`
