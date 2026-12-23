---
kind: draft
spec: AH-I009-S05
updated: 2026-12-22
---

# DRAFT of AH-I009-S05

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `opened_by_claude.ts` | AC-1 tests exist and fail | cloud | — | 90 |
| 2 | `scripts/opened_by_claude.ts`; AH-I007-S03's merge script uses it | AC-1, AC-2 | cloud | 1, AH-I007-S03 done | 150 |
| 3 | Merge rule sentence, new ADR, ADR-H13 `amended_by`, EXECUTOR.md "Identity" | AC-3 | cloud | 2 | 140 |
| 4 | Round workflows mint the App token; artifact names move to the App (pushed by a chat session) | AC-4 | cloud | 3, S04 done | 120 |
| 5 | One App PR and one chat PR merge by the rule | BC-1, BC-2; SPEC to `done` | cloud | 4 | 0 |
