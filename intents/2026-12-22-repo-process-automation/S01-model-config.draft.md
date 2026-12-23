---
kind: draft
spec: AH-I007-S01
updated: 2026-12-22
---

# DRAFT of AH-I007-S01

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Schema, fixtures and `model_config.test.ts` (red) | tests for AC-1 and AC-2 exist and fail | ~150 | cloud | — |
| 2 | `scripts/model_config.ts` (`get`, `check`) | AC-1 and AC-2 tests pass | ~200 | cloud | 1 |
| 3 | `.github/models.yaml`, `workshop-live.yml` reads it, `check` in `Lint` | AC-3 for agent-harness; `check` passes on the tree | ~120 | cloud | 2, #80 merged |
| 4 | llm-homelab: `.github/models.yaml` and the `bench-scripts` step | AC-3 for llm-homelab | ~60 | cloud | 3 on `main` |
| 5 | Live run on `main` after the merge, linked in the PR | BC-1 | ~10 | cloud | 3 merged |
