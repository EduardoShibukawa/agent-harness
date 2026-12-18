# `workshop` — Agent Map & Invariants

## Slice Map
- `state` — append-only SQLite event log, redaction before insert, task projection, restart recovery (SPEC-H62 T03/T04)
- `trace` — W3C trace context per task attempt, allowlisted spans, OTLP JSON writer (SPEC-H63 T01)
- `tasks` — risk-based attempt/time policy, one supervised runner per task attempt (SPEC-H62 T05)
- `escalation` — escalation packet, bounded queue (5), human answer resume/close (SPEC-H62 T06)
- `capabilities` — versioned capability registry, envelope, read-only `repo.*`/`state.*` (SPEC-H62 T07)
- `harness` — `hkit` via Port (`harness.verify` receipt) and explicit-trigger `harness.fast_check` (SPEC-H62 T08/T09)
- `sandbox` — separate OS-process code-mode runner, script policy, OS sandbox (SPEC-H62 T10/T11)
- `intent` — intent contract, design packet, JUDGE gate before task materialization (SPEC-H62 T12)
- `verify` — independent AC recipe verifier bound to the tree hash (SPEC-H66 T02)
- `review` — PR contract body (SPEC-H62 T13)
- `setup` — `workshop.setup` inspect / dry-run plan / read-back verify (SPEC-H64 T02)
- `metrics` — metric dictionary and deterministic rollup (SPEC-H63 T02)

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