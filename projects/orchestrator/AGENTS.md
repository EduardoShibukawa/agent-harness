# `workshop` — Agent Map & Invariants

## Slice Map
- `state` — SQLite event log, derived views, redaction, restart recovery (T2)
- `tasks` — Task materialization, dispatch, attempt caps, deadlines (T3)
- `escalation` — Human escalation packets, triggers, bounded queue (T3/T6)
- `capabilities` — Versioned read-only API, `hkit` CLI via Port/JSON (T4)
- `harness` — Fast-check capability (compile/type/lint/focused test) (T4)
- `sandbox` — OS-process Elixir runner, JSON-lines, macOS/Linux sandbox (T5)
- `intent` — Intent intake, `intent_contract`, questions (T6)
- `trace` — OpenTelemetry, trace_id/span_id, receipts (T2/T6)
- `verify` — Deterministic gates, receipts, property/fuzz (T7)
- `review` — PR contract, risk class, JUDGE integration (T6)
- `setup` — Mix skeleton, `mise` tasks, warnings-as-errors (T1, this slice)
- `metrics` — Token/success/attempt/time per model×profile×role (T7)

## Invariants
- No `Code.eval_*` of model input in the main BEAM.
- Redaction via `hkit-redact` CLI before any durability write.
- State DB path: absolute, defaults to `.storage/orchestrator/state.db` resolved via git common dir.
- Vertical slice: code under `lib/workshop/<slice>/`, tests under `test/workshop/<slice>/`.
- Pure functions for decisions; I/O at slice edge; `@spec` on public functions.
- Tests name AC with `# SPEC-H62:AC-<n>`; no mocks of own modules.

## Check Command
```bash
mise run workshop:check
```