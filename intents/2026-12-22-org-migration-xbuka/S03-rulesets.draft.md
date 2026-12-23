---
kind: draft
spec: AH-I009-S03
updated: 2026-12-22
---

# DRAFT of AH-I009-S03

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `rulesets_check.ts` (offline and live) | AC-1, AC-2 tests exist and fail | cloud | — | 110 |
| 2 | `scripts/rulesets_check.ts`; both repos' `.github/rulesets/main.json` from S01's snapshots | AC-1, AC-2 pass | cloud | 1, S01 snapshots | 220 |
| 3 | Runbook section "Rulesets" | AC-3 | cloud | 2 | 60 |
| 4 | Owner imports both files, then deletes the classic protection | BC-1 | owner | 3, S01 done | 0 |
| 5 | First PR in each repo merges through the rulesets | BC-2; SPEC to `done` | cloud | 4 | 0 |
