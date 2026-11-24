# Report: Wire `hkit run wrap` into the opencode adapter (trace auto-injection)

Date: 2026-11-23 · Worktree: `run-wrap-opencode-adapter` · Not committed (per brief).

## Design Gate (≤ 10 lines)

- **Target:** every Orca-launched OpenCode session gets `TRACEPARENT`/`TRACESTATE`/`HKIT_OTEL_JSONL` by default, parented to a harness-derived run.
- **Files (3):** `adapters/opencode_plugin.ts`, `adapters/opencode_plugin.test.ts`, this report.
- **Deepest module plan:** `seedTraceEnv()` in the plugin — if `TRACEPARENT` is absent and `ORCA_AGENT_SESSION_ID` is set, execute `hkit run wrap -- true` once, parse `output=` from stdout, read `<output>/meta.json`, and set `process.env` before the tracer is constructed.
- **Non-Goals:** no Rust changes (`run wrap` already works); no Orca config edits; no re-exec of opencode; no mutation of Orca's own process env.

## Where env injection is actually possible (investigation result)

1. **opencode plugin hooks** — there is no hook that wraps subprocess env for the opencode process itself. But the plugin runs *inside* the opencode (Node) process: mutating `process.env` at plugin-load time IS inherited by every subprocess opencode spawns afterwards (shell tool calls, spawned agents). The `OpencodeTracer` is constructed after the plugin loads, so seeding before construction also parents `agent.task` to the hkit root span.
2. **Orca agent launch config** — outside this repo's control (host-side); only documented as the alternative.
3. **Shell wrapper** — `hkit run wrap -- opencode ...` remains the complete host-level fix; the plugin path is the in-repo default.

## What was wired

- `adapters/opencode_plugin.ts`: added `seedTraceEnv()` (~40 LOC) and a single call site before `new OpencodeTracer()`. Reuses `hkit run wrap` verbatim (which derives the run from `ORCA_AGENT_SESSION_ID`, publishes the trace, writes `meta.json`) — zero Rust changes, Subtraction-First. Best-effort/fail-open on seeding failure: the session runs unseeded, telemetry never blocks a tool call (same discipline as the rest of the plugin).
- `adapters/opencode_plugin.test.ts`: one new contract test — missing `TRACEPARENT` + `ORCA_AGENT_SESSION_ID` set → env seeded from (fake) `run wrap` meta.json and the tracer parents to the seeded TRACEPARENT. 4/4 pass.

## Gates

- `cargo fmt --all -- --check` → PASS
- `cargo clippy --workspace --all-targets -- -D warnings` → PASS
- `cargo test` → PASS (61 + full suite green; no Rust files touched)
- `node --experimental-strip-types --test adapters/opencode_plugin.test.ts` → 4 pass / 0 fail

## Smoke evidence (real binary, real plugin)

1. `ORCA_AGENT_SESSION_ID=smoke-test-123 hkit run wrap -- /bin/sh -c 'echo $TRACEPARENT...'` → child saw `TRACEPARENT=00-1b59…-…-01`, `HKIT_OTEL_JSONL=.storage/harness/runs/wrap_smoke-test-123/trace.otlp.json`, `ORCA_RUN_ID=wrap_smoke-test-123`, exit 0.
2. Plugin loaded in Node with real `hkit` (`HKIT_BIN=~/.local/bin/hkit`, `ORCA_AGENT_SESSION_ID=plugin-smoke-1`, no `TRACEPARENT`): env seeded to `TRACEPARENT=00-8066…`, `TRACESTATE=orcasess=plugin-smoke-1,orcaagent=opencode,…,orcarun=wrap_plugin-smoke-1`, `HKIT_OTEL_JSONL=…/wrap_plugin-smoke-1/trace.otlp.json`; after one tool call + `session.idle`, the JSONL file gained 2875 bytes of OTLP spans parented to the hkit root trace.

## Limitations (fail-closed honesty)

- **Seeding happens at plugin load, not process spawn.** Env vars set via `process.env` are invisible to anything that read the env before the plugin loaded and to Orca's own process. Subprocesses spawned by opencode's shell tool after load DO inherit the trace context — that covers the contract "tool calls inside the session carry TRACEPARENT".
- **Requires `hkit` on PATH (or `HKIT_BIN`) and a discoverable `harness.yaml`** (the plugin already gates on `findHarnessRoot`). If `run wrap` fails (no hkit, no session id), the session runs unseeded — telemetry is fail-open by design; the report says so explicitly rather than pretending injection succeeded.
- **Idempotence note:** `run wrap` derives `run_id=wrap_<session_id>` and overwrites the run dir on re-seed; per-session this is once, but a manual rerun replaces `meta.json`/`trace.otlp.json`.
- **Host-level complete fix (recommended for Orca):** launch opencode as `hkit run wrap -- opencode …` so even the opencode process itself is born with the trace env; the plugin path is the in-repo fallback/default for sessions Orca spawns bare.
- `adapters/opencode_plugin.ts` is 338 L: the ≤ 50 LOC adapter guidance applies to the JSON shims; this TS plugin was already 296 L and this change adds ~40 LOC of cohesive seeding logic (no new layers).
