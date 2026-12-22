---
kind: draft
spec: AH-I007-S02
updated: 2026-12-22
---

# DRAFT of AH-I007-S02

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `publish` with a fake API | AC-1 to AC-3 tests exist and fail | ~180 | cloud | — |
| 2 | `scripts/pr_artifacts.ts` (`publish`, `whoami`) | AC-1 to AC-3 pass | ~250 | cloud | 1 |
| 3 | `scripts/review_render.ts` with its test | AC-4 passes | ~200 | cloud | — |
| 4 | "Publishing" section in both rubrics, paragraph in EXECUTOR | doc lines of the verifier pass | ~40 | cloud | 2, 3 |
| 5 | One real review published with the scripts, linked in the PR | BC-1, BC-2 | ~10 | cloud | 4 |
