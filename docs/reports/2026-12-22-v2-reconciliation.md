# V2 Reconciliation — Milestone vs Implementation

Date: 2026-12-22

## Verified with real usage (not just tests)

- hkit dogfood: `hkit verify --format json` on python fixture → PASS, tests_run=1. `hkit metrics`, `hkit doctor`, `hkit hook` available.
- Workshop demo: `mix workshop.demo --fixture /tmp/pfx` → stopped_at=null, span_completeness=100, verify PASS.
- Intake/inbox: E2E over Unix socket → normalize, approve, enqueue, next_approved, mark_picked, inbox open/list/answer/cancel/expire, wait_free all ok. Owner checks and expiry enforced.
- Memory: `Workshop.Memory` store/load/list with OKF bundles verified manually.
- Decision ladder: `Workshop.Decision.Ladder` chains deterministic→classifier→model with audit; verified with sample runs.

## Partially implemented (stubs remain)

- SPEC-H76 T03-T05: plan review diff function exists; autonomy runner accepts stages; decision ladder not wired to server.
- SPEC-H77: classifier and model are keyword/confidence heuristics; LLM layer is not wired.
- SPEC-H78 T02-T05: session lifecycle, project/user roots, promotion, export/import/retention not implemented.

## Not implemented

- SPEC-H62/H64/H65 (workshop CI/CD, risk review, specialized agents).
- SPEC-H67/H68/H71 (agent runtime, communication, goal loop).
- Agent.Memory is a simple notes file (not OKF).

## Conclusion

V2 milestone is partially met. The verified slice (hkit dogfood + workshop demo + intake/inbox + memory T01 + decision ladder skeleton) is real and usable. Broader V2 capabilities are gaps, tracked, not counted as complete.
