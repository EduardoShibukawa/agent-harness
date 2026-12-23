---
kind: draft
spec: AH-I009-S02
updated: 2026-12-22
---

# DRAFT of AH-I009-S02

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `org_inventory.ts org` and `selfhosted_guard.ts` | AC-1, AC-2 tests exist and fail | cloud | — | 140 |
| 2 | `org` mode with `--expect`, `selfhosted_guard.ts`, guard step in both repos' CI | AC-1, AC-2 pass | cloud | 1 | 280 |
| 3 | Expected-state file, runbook section, llm-homelab runner doc | AC-3 | cloud | 2 | 120 |
| 4 | Owner: runner group, org runners registered with the same labels (Mac session on his go), org secrets and variable, org fork approval | org runners online | owner, mac | 3, S01 done | 0 |
| 5 | One dispatch per runner per repo and one model call per repo on the org key | BC-2, BC-3 | mac, cloud | 4 | 20 |
| 6 | Owner removes repo-level runners and secret copies; workflows read the org values | BC-1; SPEC to `done` | owner, cloud | 5 | 40 |
