---
kind: draft
spec: AH-I009-S01
updated: 2026-12-22
---

# DRAFT of AH-I009-S01

| # | Task | Acceptance | Where | Depends on | Size (diff lines) |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests for `org_inventory.ts` and `owner_refs.ts` (fake `gh`) | AC-1, AC-2, AC-3 tests exist and fail | cloud | — | 120 |
| 2 | `scripts/org_inventory.ts` (`snapshot`, `diff`) and `scripts/owner_refs.ts`, not yet wired into CI (live files still name the old owner) | AC-1, AC-2 pass; AC-3 tests pass | cloud | 1 | 280 |
| 3 | Runbook `docs/reference/xbuka-org.md`, section "Transfer" | AC-4 | cloud | 2 | 80 |
| 4 | Sweep PRs in both repos (draft until the transfer): live references to `Xbuka/`, and the `owner_refs.ts` step in agent-harness `Lint (fmt + clippy)` and llm-homelab `Secret Scan (gitleaks)` | `owner_refs.ts` passes on the PR trees; AC-3 complete | cloud | 2 | 200 |
| 5 | Before snapshots of both repos, attached to the PR | two JSON files, no `unreadable` on secrets, runners or protection | cloud (or the owner's `gh`) | 2, start gate | 0 |
| 6 | Owner: quiet window, `pause: true`, transfer both repos keeping their names | BC-1 | owner | 5 | 0 |
| 7 | Merge the sweep PRs, after snapshots and diffs; owner recreates what is listed; `pause: false` | BC-2, BC-3; SPEC to `done` | cloud, owner | 6 | 40 |
