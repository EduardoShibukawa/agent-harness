---
kind: draft
spec: AH-I007-S02
updated: 2026-12-22
---

# DRAFT of AH-I007-S02

| # | Task | Acceptance | Where | Depends on |
|---|---|---|---|---|
| 1 | Fixtures and red tests for `publish` with a fake API | AC-1 to AC-3 tests exist and fail | cloud | — |
| 2 | `scripts/pr_artifacts.ts` (`publish`, `whoami`) | AC-1 to AC-3 pass | cloud | 1 |
| 3 | `scripts/review_render.ts` with its test | AC-4 passes | cloud | — |
| 4 | "Publishing" section in both rubrics, paragraph in EXECUTOR | doc lines of the verifier pass | cloud | 2, 3 |
| 5 | One real review published with the scripts, linked in the PR | BC-1, BC-2 | cloud | 4 |
