---
kind: draft
spec: AH-I007-S06
updated: 2026-12-22
---

# DRAFT of AH-I007-S06

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Find the Orca launch and stop commands with the Orca session; `.harness/orchestrator.yaml`; baseline `session-cost` run | launcher named; BEFORE_RUN recorded | ~120 | mac | S05 done |
| 2 | Synthetic fixtures; `scripts/session_cost.ts` with `compare` and its test | AC-3 passes | ~260 | cloud | — |
| 3 | `scripts/context_supervisor.ts` with its test (fake launcher) | AC-1, AC-2 pass | ~250 | cloud | 2 |
| 3b | Session rules in the supervisor (model tier, titles, open question, state path) with tests | AC-6 passes | ~200 | cloud | 3 |
| 4 | `GENERAL.md`, `SPEC.md`, `SKILL.md` links; the owner installs the hook | AC-4 passes; switch date recorded | ~180 | cloud | 3 |
| 5 | Three working days on the new setup; AFTER_RUN and `compare` in the PR | BC-1, BC-2 | ~20 | mac | 4 |
| 6 | `scripts/exec_compare.ts` with its test; 3 Duet and 3 local tasks recorded; `Execution comparison` artifact; SPEC to `done` | AC-5, BC-3 | ~200 | cloud and mac | 4 |
