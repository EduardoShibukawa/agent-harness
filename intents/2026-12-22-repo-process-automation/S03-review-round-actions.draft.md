---
kind: draft
spec: AH-I007-S03
updated: 2026-12-22
---

# DRAFT of AH-I007-S03

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Recorded API fixtures and red tests for the queue and the merge gate | AC-1 to AC-3 tests exist and fail | ~250 | cloud | — |
| 2 | `scripts/review_queue.ts` (queue, `audit-merges`) | AC-1 passes | ~200 | cloud | 1 |
| 3 | `scripts/merge_gate.ts` | AC-2, AC-3 pass | ~220 | cloud | 1 |
| 4 | `review-round.yml` (schedule commented out), `.github/prompts/review-round.md`, EXECUTOR paragraph; delivery 1 PR | AC-4 passes; PR merged by the current process | ~280 | cloud | 2, 3, S01 and S02 done |
| 5 | Dispatch one round from `main` on a real Claude PR, link the run | BC-1 | ~10 | cloud | 4 on `main`, Q1 secret set |
| 6 | Delivery 2: schedule on; llm-homelab caller pinned to the delivery 1 SHA | BC-2 | ~120 | cloud | 5 |
| 7 | After 7 days: `audit-merges` on both repos, results in the PR; SPEC to `done` | BC-3 | ~20 | cloud | 6 |
