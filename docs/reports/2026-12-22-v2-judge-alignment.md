# V2 Judge Alignment Report

Date: 2026-12-22

## Summary
The V2 slices S1-S5 have modules that compile and tests pass, but most are minimal stubs. They are not aligned with the full spec scope. The workshop demo now runs end-to-end with real hkit after fixing `hkit verify --json`.

## Status by spec
- SPEC-H75 (hkit dogfood): implemented and verified (`hkit metrics`, verify JSON fix).
- SPEC-H73 (agent): T05-T09 modules present but several are stubs (server is minimal, context loaders return :ok, redaction/trace are no-ops).
- SPEC-H74 (workshop): T02-T07 modules present but server protocol has no methods; pipeline stages/baseline/judge/model profiles are stubs; observability/eval are no-ops.
- SPEC-H76 (intake/inbox/plan/autonomy): modules present but intake queue has no persistence; inbox store is basic append/read; plan review diff returns empty; autonomy runner does not call stages.
- SPEC-H77 (decision ladder): modules present but policy/ladder/classifier/jev/llm_last/audit/promotion are stubs.

## Gaps
1. No real persistence for intake queue and inbox (only append/read).
2. No server protocol methods wired (inbox/answer/wait-free, plan review).
3. Decision ladder does not actually chain layers or audit.
4. Observability/eval are no-ops.
5. SPEC-H78 (memory + OKF) has no tasks; spec is draft.
6. Pending specs with tasks: SPEC-H62, H64, H65, H67, H68, H71.

## Recommendations
1. Do not claim specs closed; mark modules as stub and add AC tests per task.
2. Implement one spec at a time with real logic and tests, starting with SPEC-H76 (intake+inbox) because autonomy depends on it.
3. Use `mix workshop.demo` as the integration gate for each change.
4. Keep annotating fixes as INTENT/tasks in `.storage/orchestrator/decisions/`.

## Next action
Pick one spec (recommended: SPEC-H76 T01-T02 persistence + server wiring) and implement with tests.
