---
kind: draft
spec: AH-I007-S09
updated: 2026-12-23
---

# DRAFT of AH-I007-S09

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Delegated good and planted fixtures; the `by: coordinator` rule and the `owner_only` rule in `spec_check.ts`, with tests | AC-1, AC-2 pass | ~240 | cloud | — |
| 2 | README, EXECUTOR, template and the "Delegated approval" line in both intent files | AC-3, AC-4 pass | ~90 | cloud | 1 |
| 3 | First approval by delegation after the merge, checked on `main`; SPEC to `done` | BC-1 | ~20 | cloud | 2 merged |
