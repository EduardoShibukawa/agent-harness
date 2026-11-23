# Trace Observability Fix — Report

## Root cause

Every agent launched in Orca minted a disconnected trace: `hkit run start` always
called `start_root_trace(..., &[])`, ignoring any incoming `TRACEPARENT`/Orca
session identity, and adapters seeded `traceId` from a parsed `TRACEPARENT` that
was never correlated with the Orca session. The root `agent.task` span was
exported with `Status::Unset`, so `success_rate` undercounted, and
`hook_events.jsonl` carried no `trace_id`.

## Fix

- `otel.rs`: seed `orcasess` from `ORCA_AGENT_SESSION_ID` (when present in the
  env slice), keep `orcarun`/`orcawt`/`orcaagent`; set the root span
  `Status::Ok` before export; replace the hand-rolled OTLP serializer with
  `opentelemetry-proto` 0.33 (`with-serde` + `gen-tonic-messages`), preserving
  the flat span shape (`traceId`, `spanId`, `parentSpanId`, `flags`,
  `startTimeUnixNano`, `attributes[{key,value}]`, `status.code`).
- `run.rs`: pass the relevant process env (incl. `ORCA_AGENT_SESSION_ID`) into
  `start_root_trace`; publish `ORCA_RUN_ID`/`ORCA_WORKSPACE_ID`/`ORCA_AGENT` for
  every agent; `run end` gains `--no-resource-profile` / `--ptop-seconds`.
- `correlate.rs`: recognize `orcasess` as a session key; expose `session_id`.
- `hooks.rs`/`hook.rs`: add `trace_id` to `HookEvent` and populate it from
  `TRACEPARENT` at all five construction sites.
- Adapters: read `orcasess` from `TRACESTATE` and record `orca.session_id`.

## Gates

- `cargo fmt --all -- --check` clean
- `cargo clippy --workspace --all-targets -- -D warnings` clean
- `cargo test` (core + cli) pass
- Adapter contract tests pass

## Residual gaps

- `hkit run wrap` / launch-flag derivation from `orca agent show` is not yet
  wired; `run start` remains the fallback and inherits session context via env.
- No Silver/Gold ETL, dashboards or alerts added (docs/specs only).
- Bronze untouched (read-only).