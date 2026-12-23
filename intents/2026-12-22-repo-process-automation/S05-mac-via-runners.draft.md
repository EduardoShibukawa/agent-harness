---
kind: draft
spec: AH-I007-S05
updated: 2026-12-22
---

# DRAFT of AH-I007-S05

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Fixtures and red tests with a fake `gh` | AC-1, AC-2 tests exist and fail | ~150 | cloud | — |
| 2 | `scripts/mac_dispatch.ts` (`run`, `audit`) | AC-1, AC-2 pass | ~260 | cloud | 1 |
| 3 | llm-homelab: `runner` input and the light branch in `agent-harness-mac.yml`, runner doc rule | AC-3, AC-4 (llm-homelab part) | ~120 | cloud | llm-homelab #22, #23 merged |
| 4 | EXECUTOR.md rule and examples | AC-4 (agent-harness part) | ~40 | cloud | 2 |
| 5 | Real `doctor` on `mac-light` and `verify` on `llmh-gpu` through the script | BC-1 | ~10 | mac | 3 on `main`, light runner installed |
| 6 | After 7 days: `audit` on both repos, result in the PR; SPEC to `done` | BC-2 | ~20 | cloud | 5 |
