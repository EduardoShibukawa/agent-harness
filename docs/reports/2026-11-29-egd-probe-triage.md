# EGD Probe Triage (2026-11-29)

## Classification: [ RESULTADO retomável ]

Justification: The EGD probe is a structured framework with `runner.py`, `report.py`, fixtures, and a README that defines a repeatable comparison across EGD approaches (TDD, BDD, ATDD, SBE, egd_agent). It produces measurable, quantitative results (token counts, latency, quality metrics) that can be re-run with different domains (simple/complex/feature) or approaches. Previous runs have generated data stored in `.storage/harness/egd_probe/`, and the design explicitly states outputs land in `results.json`/`report.md`. It is not a one-off scratch exercise but a disciplined probe with a defined process, hidden test suite, and aggregated outputs.

## T04 Measurement Status: pending-measurement

The `done_when` for SPEC-H31 T04 requires both:
- `.storage/dogfood-h24/h31/REPORT.md` — **EXISTS** (full report from round 7, n=3)
- `.storage/dogfood-h24/h31/token-analysis/tool_rows_r7.json` — **NOT FOUND**

Since `tool_rows_r7.json` does not exist, the T04 measurement cannot be considered complete. The owner must authorize running the measurement on fresh alti worktrees to produce the missing token-analysis data. Until then, the status is `pending-measurement`.

## Untracked Files Decision

- `docs/tasks/SPEC-H31/T04.md` — committed as the T04 brief, referenced alongside the triage report
- `harness/egd_probe/` — committed as retrievable probe code (RESULTADO RETOMÁVEL); code framework preserved for re-execution
- No `.storage/` modifications committed per invariants