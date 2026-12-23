---
kind: draft
spec: AH-I009-S04
updated: 2026-12-22
---

# DRAFT of AH-I009-S04

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `app_token_check.ts` and the allowlists | AC-1, AC-2 tests exist and fail | cloud | — | 120 |
| 2 | `scripts/app_token_check.ts` and its CI step in both repos; runbook section "GitHub App" | AC-1, AC-3 | cloud | 1 | 260 |
| 3 | Owner: create the App with the Scope 1 permissions, install it on the two repos, key in `xbuka-app`, `XBUKA_APP_ID` and `XBUKA_APP_SLUG` in the org | BC-1 | owner | 2, S03 done | 0 |
| 4 | Allowlists in both repos and the `App smoke` workflow (pushed by a chat session) | AC-2; BC-2 run green | cloud, mac | 3 | 140 |
| 5 | Swap the `mac-dispatch` token for an App token in AH-I007-S04's workflow, or record that it mints the App token from the start; owner revokes the token | BC-3; SPEC to `done` | cloud, owner | 4 | 60 |
