---
kind: draft
spec: AH-I003-S01
updated: 2026-12-22
---

# DRAFT of AH-I003-S01

> **Draft, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Recipe table, mix task, SPEC-H79 frontmatter and tests | AC-1 to AC-3 | ~290 | cloud | — |
| 2 | Run the boundary check and record the result in the PR | BC passes | 0 | cloud | 1 |

## Touch files per task

- **1:** `projects/orchestrator/lib/workshop/verify/recipes.ex`, `projects/orchestrator/lib/workshop/verify/ac_verifier.ex`, `projects/orchestrator/lib/mix/tasks/workshop.recipes.ex`, `projects/orchestrator/test/workshop/verify/recipes_test.exs`, `docs/apps/hkit/specs/SPEC-H79-docs-by-app-and-task-required.md`

Task 2 is a check, not a slice. The SPEC has no dependency; Q2 needs an answer first.
