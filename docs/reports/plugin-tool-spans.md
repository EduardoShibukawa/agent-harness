# Report: Plugin tool-call/LLM spans → non-zero verdict metrics

Worktree: `plugin-tool-spans` (on `main` @ `6143e63`, `run-wrap-opencode-adapter`). Not committed.

## Design Gate (≤ 10 lines)

1. Target: verdict metrics non-zero for real opencode sessions (llm_calls, tokens, tool_calls, latency).
2. Gap found: **(a)** — `hkit run end` already counts `tool.call`/`llm.call` spans (`metrics.rs::RunMetrics::from_spans`); the plugin never emitted `llm.call` spans, so only the session-level `agent.task` (+ `tool.call`) existed.
3. Files: `adapters/opencode_plugin.ts`, `adapters/opencode_plugin.test.ts`, this report. Rust: zero changes.
4. Identity: source of truth = run-wrap `meta.json` via `seedTraceEnv()`; plugin derives `gen_ai.system` with the same mapping as Rust `gen_ai_system()`.
5. Non-Goals: no CLI/core changes, no new crates, no prompt/completion content in attributes.
6. Deepest plan: `OpencodeTracer.llmUsage()` per assistant message id (create on first `message.updated`, refresh token attrs on each update), wired through the plugin `event` hook.

## Gap analysis (verified, not assumed)

- `run.rs::build_verdict` → `RunMetrics::from_spans` counts spans by **name** (`tool.call`, `llm.call`) and token attrs `gen_ai.usage.input_tokens`/`gen_ai.usage.output_tokens`; latency percentiles from `llm.call` durations. All plumbing was already correct and tested (`metrics.rs` tests).
- The dogfood traces had no `llm.call` spans at all → `llm_calls=0`, `tokens_*=0`, `latency_*=0`.
- Latent mismatch: metrics marks a tool call failed on **presence** of attr `hkit.error`; the plugin only wrote `tool.error`. Fixed as part of this change.

## What changed (adapters/opencode_plugin.ts only, 422 L ≤ 650 L)

1. **`llm.call` spans**: new `OpencodeTracer.llmUsage(messageId, model, inputTokens, outputTokens)` — one span per assistant message (kind=client, parent = run root), attrs `gen_ai.system`, `gen_ai.request.model`, `gen_ai.operation.name=chat`, `gen_ai.usage.{input,output}_tokens`. Span created on first `message.updated`, token counters refreshed on every subsequent update (OpenCode emits growing usage per message); end time tracks the last update (zero-length spans get the session end at `finish()`). Wired via a new `event` hook handler that accepts only `{type: "message.updated", properties.info.role === "assistant"}` with numeric `tokens` — defensive against host schema drift; user messages and malformed payloads emit nothing.
2. **`hkit.error`**: `toolResult()` now sets `hkit.error` **only when an error exists** (presence = failure in `metrics.rs`); `tool.error` kept for backward compatibility.
3. **Identity normalization**: `runAttributes()` now emits `gen_ai.system` on the plugin's `agent.task` span via new exported `genAiSystem(agent)` — a mirror of the Rust `gen_ai_system()` mapping (`centai→centai`, `qwen→ollama`, `dsh→deepseek`, else `openai`). `llm.call` spans use the same mapping. `orca.agent` continues to come exclusively from `seedTraceEnv()`'s `meta.json` (run-wrap source of truth), never invented by the plugin. This removes the run A (`orca.agent=centai`+`gen_ai.system=centai`) vs run B (`orca.agent=opencode`+`gen_ai.system=openai`) inconsistency: within any trace, `gen_ai.system` is now always a deterministic function of the agent identity, agreed by root and child spans. (The cross-run difference itself is environmental — `ORCA_AGENT`/`--agent` chosen by the host at `run wrap`/`run start`; documented as a limitation below.)

## Tests

- Plugin (`node --test`): 6/6 pass — new tests: `message.updated` → exactly one `llm.call` span with refreshed token attrs, parented to the run root, no message-id/content leakage; identity normalization (`ORCA_AGENT=centai` → `gen_ai.system=centai` on `agent.task`) and `hkit.error` on failure (and absence on success).
- Rust: no source changes; `cargo test` 68+3+61 pass (re-confirmed the metric-counting path is unchanged).

## Gates

- `cargo fmt --all -- --check` ✅ · `cargo clippy --workspace --all-targets -- -D warnings` ✅ · `cargo test` ✅ (68+3+61, 0 failed)
- `node --experimental-strip-types --test adapters/opencode_plugin.test.ts` ✅ (6/6)

## End-to-end smoke (real plugin inside `hkit run wrap`, real `hkit run end`)

Driver: node script importing `adapters/opencode_plugin.ts`, driven through its real hook surface (`tool.execute.before/after`, `event` ×2, `session.idle`) under `HKIT_OTEL_JSONL` seeded by `hkit run wrap`.

**Before** (`wrap true`, no plugin spans) — `run end wrap_smoke-before`:

```json
{"spans_total": 1, "llm_calls": 0, "tokens_input": 0, "tokens_output": 0,
 "tool_calls_total": 0, "tool_calls_failed": 0, "latency_p50_ms": 0.0}
```

**After** (`wrap_smoke-after2`, `agent=opencode`, model `glm-5.3-flash-free`):

```json
{"spans_total": 4,
 "span_kinds": [["agent.task", 2], ["llm.call", 1], ["tool.call", 1]],
 "llm_calls": 1, "tokens_input": 150, "tokens_output": 60,
 "tool_calls_total": 1, "tool_calls_failed": 0,
 "latency_p50_ms": 122.0, "hook_allows": 2}
```

Trace-level identity check on the after-run JSONL: both `agent.task` spans carry `orca.agent=opencode` + `gen_ai.system=openai`; the `llm.call` span carries `gen_ai.system=openai` — consistent. All spans share one `traceId`, no orphans.

`status: FAIL` in both runs is the **receipt gate** (no `hkit verify` receipt in the scratch worktree), not a span problem — `run end` is fail-closed by design and metrics are independent of it.

## Limitations

- `run end` emits one `llm.call` span **per assistant message**, not per provider API call; latency is message-first-seen → last-update, which approximates (slightly under-estimates) streaming latency.
- Token counters reflect OpenCode's per-message usage snapshot (`tokens.input/output`); cache/reasoning tokens are not split out.
- Cross-run agent identity is still whatever the host passes to `run wrap`/`run start` (`ORCA_AGENT`/`--agent`); the plugin now cannot disagree with the root span, but the host remains the source of truth.
- A second `agent.task` span (plugin session span) exists by design as a child of the hkit root; correlation picks the first (hkit root) as `root_span_id`.
- Smoke used a synthetic driver of the plugin's real hook surface; dogfood runs on live Orca sessions should confirm identical shapes (fail-closed note: if OpenCode renames the `message.updated` usage payload, the `event` hook degrades to zero `llm.call` spans — metrics return to 0, never to wrong values).
