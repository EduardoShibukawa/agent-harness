---
type: Spec
id: SPEC-H27
title: Claude LLM Spans and Antigravity Hook trace_id
description: "Draft spec for two deferred telemetry gaps: `llm.call` spans with token usage for Claude Code sessions, and a `trace_id` on Antigravity (AGY) hook events. Evidence and ACs only; no implementation tasks are opened until owner decision and cross-model review."
rag_index: false
tags: [spec, otel, claude, antigravity, telemetry]
related:
  - docs/specs/SPEC-H24-install-portability-and-trace-attribution.md
  - docs/specs/SPEC-H26-end-of-run-verify-gate.md
  - docs/specs/SPEC-H17-agy-post-contract-and-harness-hygiene.md
created: 2026-11-27T19:00:00Z
updated: 2026-11-29T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
delivery_note: "real-session evidence E10/E11 open"
acs:
  AC-1: "With a Claude Stop payload carrying `transcript_path`, hkit reads only a bounded tail of that Bronze transcript through a read-list path and emits one `llm.call` span per qualifying assistant API response, without altering the Stop decision or exit code."
  AC-2: "Each Claude span uses the existing GenAI attribute vocabulary (`gen_ai.system`, `gen_ai.request.model`, `gen_ai.operation.name=chat`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, `gen_ai.response.finish_reason`) and the token arithmetic defined in this spec; lines without parseable usage, model or timestamps emit no span."
  AC-3: "Claude spans are written only to an existing OTLP sink (`HKIT_OTEL_JSONL`, else the current run's `.storage/harness/runs/<run_id>/trace.otlp.json`); no file is created or modified under a Bronze path."
  AC-4: "A replay of the same Stop hook over the same transcript tail does not emit duplicate `llm.call` spans for already-recorded responses."
  AC-5: "Every AGY hook event appended by `record_hook_event` carries a non-null `trace_id` derived with the same precedence as AGY tool spans: `TRACEPARENT` when valid, else blake3 of the hook payload's `conversationId` truncated to 32 hex chars."
  AC-6: "For an AGY conversation the hook event `trace_id` equals the `traceId` of its `tool.call` spans; with neither a valid `TRACEPARENT` nor a `conversationId`, the hook event keeps `trace_id: null` and no decision changes."
  AC-7: "No existing contract shape changes: `HookEvent.trace_id` remains `Option<String>`, `schemas/run_verdict.schema.json` keeps `trace_id` as `string|null`, and no host hook payload schema is rewritten without a new AC."
  AC-8: "Failures are silent and best-effort: a missing sink, unreadable transcript, malformed JSONL line, or absent `conversationId` never denies, defers or changes a hook decision, and never leaks transcript content into `payload_preview` or span attributes."
---

# SPEC-H27 — Claude LLM Spans and Antigravity Hook `trace_id` (active)


## Status: active — AC-1..AC-6 implemented (best-effort); evidence E10/E11 tracked as open

AC-5 and AC-6 (AGY hook event `trace_id`) are delivered by T01
(`docs/tasks/SPEC-H27/T01.md`, `hook_event_tests.rs`). AC-1..AC-4 (Claude `llm.call`
spans) still need a real Claude session for evidence and a cross-model review. Items
marked **a confirmar com evidência** stay open until that session exists.

## Objetivo

*Log:* 2026-12-11 — T01 delivered AC-5/AC-6; spec stays `draft` for AC-1..AC-4.

1. Give Claude Code sessions the same `llm.call` telemetry the other hosts already emit: one span per assistant API response, with model, input/output token usage and duration, joined to the run trace.
2. Give Antigravity (AGY) hook events a `trace_id` that matches the `traceId` their tool spans already use, so `hook_events.jsonl` can be joined to a run trace.
3. Answer the evidence questions below **by read-only inspection only**, keeping the Bronze sources untouched.

## Contexto

Confirmed by static reading of this repository (no runner needed):

- **Claude spans are absent but the vocabulary exists.** `crates/hkit-core/src/otel.rs:349-365` defines `llm_call_attributes` with exactly `gen_ai.system`, `gen_ai.request.model`, `gen_ai.operation.name=chat`, `gen_ai.usage.input_tokens`, `gen_ai.usage.output_tokens`, `gen_ai.response.finish_reason`. `crates/hkit-core/src/metrics.rs:62-65` aggregates `llm.call` tokens; `crates/hkit-cli/src/run_llm.rs` and `run_wrap.rs:283-311` consume those attributes. No code path currently derives a Claude `llm.call` span from a transcript.
- **A Claude transcript reader already exists, but only reports a context total.** `crates/hkit-core/src/context_budget.rs:76-134` (`latest_context_usage`) parses an assistant line's `message.usage`: `input_tokens + cache_read_input_tokens + cache_creation_input_tokens`, plus `message.model`; it skips `isSidechain`, `isApiErrorMessage` and `<synthetic>` models. This proves the field shape is known in-repo; it does not prove every real transcript conforms.
- **The Stop hook already receives a transcript pointer.** `crates/hkit-core/src/hook_payload.rs:129,447` normalizes `transcript_path` / `transcriptPath`; `tests/fixtures/hooks/claude/stop.json` carries `transcript_path`. In this repo the only consumer is the context-budget advisory (SPEC-H16).
- **AGY hook events carry a nullable `trace_id` that is never populated for AGY.** `crates/hkit-core/src/hooks.rs:20-36` declares `pub trace_id: Option<String>`; `crates/hkit-cli/src/hook.rs:286-317` (`record_hook_event`) fills it solely from `TRACEPARENT` via `trace_id_from_traceparent`. AGY has no `TRACEPARENT`, so its events get `null`.
- **AGY tool spans already solve the seeding problem.** `crates/hkit-cli/src/tool_spans.rs:77-116` uses `TRACEPARENT` when valid, otherwise `blake3(conversationId)` truncated to 32 hex chars, else a timestamp/PID fallback; `crates/hkit-cli/src/tool_spans_tests.rs:142-159` asserts the conversation-id derivation. `hook_payload.rs:446` maps `conversationId` to `session_id`, and `tests/fixtures/hooks/agy/stop.json` shows the field on a real-shaped payload. The hook-event recorder simply does not reuse this rule.
- **Bronze is a hard boundary.** `crates/hkit-core/src/lib.rs:49-56` lists `opencode.db`, `.claude/projects`, `.gemini/antigravity-cli/brain` and `.pi/agent/sessions` in `DEFAULT_PROTECTED_PATHS`; `crates/hkit-core/src/bronze.rs` denies mutating tools and inline interpreters against them. Reading is allowed only through read-list commands (`cat <path> | <cmd>` / `grep -r`), never by an interpreter opening the Bronze path as an argument.
- The gaps are the explicit Non-Goals of `docs/specs/SPEC-H24-install-portability-and-trace-attribution.md` §4 and `docs/specs/SPEC-H26-end-of-run-verify-gate.md` §4.

Still **a confirmar com evidência** (static reading cannot settle these):

- Whether a real Claude transcript line always carries a `timestamp` usable as the span's start/end, and whether `message.usage.output_tokens` is present alongside the cached-input counters on every assistant line.
- Whether a repeated Stop hook sees a stable suffix of the same transcript, and what the exact idempotency key should be (`message.id`, line `uuid`, or a hash of the response) — both need a real transcript sample.
- Whether AGY's `conversationId` is stable across all events of one conversation **and** across a resumed conversation, or whether it changes between runs.
- Whether Claude Code always supplies `transcript_path` on Stop, and the exact on-disk filename mapping for a worktree (directory slugs under `~/.claude/projects/*`).
- Whether assistant tool calls appear as separate transcript lines or inside the assistant message, i.e. whether `tool_calls` is a span attribute or only a count derived from the transcript (SPEC-H27 does not assume either).

## Evidence plan

Read-only inventory; each item names the question it closes. No Bronze file is modified, and no transcript content is copied into this repo.

| # | Path (read-only) | Question closed | Confirmation status |
|---|---|---|---|
| E1 | `crates/hkit-core/src/otel.rs:349-365`, `crates/hkit-core/src/metrics.rs:62-65`, `crates/hkit-cli/src/run_llm.rs`, `crates/hkit-cli/src/run_wrap.rs:283-311` | GenAI attribute names, token semantics, consumers of `llm.call` | **Confirmed by reading** |
| E2 | `crates/hkit-core/src/context_budget.rs:76-134` + `crates/hkit-cli/src/hook_state_tests.rs:415,721` | Claude/AGY transcript JSONL field shapes and cached-input arithmetic | **Confirmed by reading** (shape in code/tests); real-sample conformance still a confirmar com evidência |
| E3 | `crates/hkit-core/src/hook_payload.rs:129,446-447` + `tests/fixtures/hooks/claude/*` and `tests/fixtures/hooks/agy/*` | `transcript_path` and `conversationId` are available in hook payloads | **Confirmed by reading** (fixtures); live presence a confirmar com evidência |
| E4 | `crates/hkit-core/src/hooks.rs:20-36` + `crates/hkit-cli/src/hook.rs:286-317` | `HookEvent.trace_id` exists but is set only from `TRACEPARENT` | **Confirmed by reading** |
| E5 | `crates/hkit-cli/src/tool_spans.rs:77-116` + `crates/hkit-cli/src/tool_spans_tests.rs:142-159` | AGY has a stable `conversationId`-derived trace id for tool spans | **Confirmed by reading**; cross-run stability of `conversationId` a confirmar com evidência |
| E6 | `crates/hkit-core/src/lib.rs:49-56` + `crates/hkit-core/src/bronze.rs`, `bronze_lex.rs` | Allowed vs forbidden paths and the read-list rule | **Confirmed by reading** |
| E7 | `crates/hkit-cli/src/run.rs:128,275` + `crates/hkit-cli/src/run_wrap.rs:191-259` + `schemas/run_verdict.schema.json:28,156-167` | Destination (`trace.otlp.json`, `HKIT_OTEL_JSONL`), trace injection, and `trace_id` contract shape | **Confirmed by reading** |
| E8 | `git log --oneline --all --grep='trace_id\|llm.call\|claude span' -i` (`685da15`, `34dff81`, `d34a1f2`, `a7f32e6`, `83992e3`) + `docs/reports/trace-observability-fix.md` + `git log -- docs/specs/SPEC-H24-*` | History: prior hook `trace_id` fix and `llm.call` aggregation; provenance of the deferred gaps | **Confirmed by reading** |
| E9 | `schemas/spec_contract.schema.json` (`acs` object, `status` enum) + `docs/specs/SPEC-H17-...md:67` (AGY binary hook test with `conversationId`) | Contract shape for ACs and existing AGY test harness | **Confirmed by reading** |
| E10 | `~/.claude/projects/*` (directory names and one sanitized transcript tail), `~/.gemini/antigravity-cli/brain/*` (directory listing only), `opencode.db` (existence/metadata only), via `ls`/`cat <path> \| <cmd>` from a detached worktree | Real transcript timestamps, usage fields, tool-call representation, transcript_path mapping, AGY conversation-id lifetime | **Requires a real runner/transcript** — a confirmar com evidência; read-only, never mutate, no content copied into the repo |
| E11 | One live `hkit hook stop` with a real Claude payload under `HKIT_OTEL_JSONL` pointed at `.storage/harness/runs/<run>/trace.otlp.json`; one live AGY pre/post pair without `TRACEPARENT`, comparing `hook_events.jsonl` with the emitted `tool.call` spans | End-to-end join and idempotency of AC-1, AC-5, AC-6 | **Requires a real runner/transcript** — a confirmar com evidência |

## ACs

1. **AC-1 — Claude Stop emits `llm.call` spans, read-only.** Given a Claude `Stop` payload with a non-empty `transcript_path`, hkit reads only a bounded tail of that file through a read-list path and emits one `llm.call` span per qualifying assistant API response. The Stop decision, rule id and exit code are byte-for-byte unchanged; a missing/unreadable/path-unsafe transcript produces no spans and no decision change.
2. **AC-2 — Attributes and token arithmetic.** Each span carries `gen_ai.system` (provider label, a confirmar com evidência for the exact Claude value), `gen_ai.request.model` from `message.model`, `gen_ai.operation.name=chat`, `gen_ai.usage.input_tokens = input_tokens + cache_read_input_tokens + cache_creation_input_tokens`, `gen_ai.usage.output_tokens` from `message.usage.output_tokens`, and a `gen_ai.response.finish_reason` value only when the transcript supplies one; absent values are omitted, never invented as zero. Span start/end come from the transcript line timestamps converted to Unix nanoseconds; a line lacking usage, model or timestamps is skipped. Cached-input accounting must stay consistent with `latest_context_usage` (E2). `tool_calls` is **not** assumed: whether it is emitted as an attribute or count is a confirmar com evidência via E10 and needs a follow-up AC before implementation.
3. **AC-3 — Destination and Bronze safety.** Spans are appended only to `HKIT_OTEL_JSONL` when set, otherwise to the current run's `.storage/harness/runs/<run_id>/trace.otlp.json` when a run context exists; without either sink, nothing is written. No file under `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*`, `~/.pi/agent/sessions/*` or `opencode.db` is opened for write, renamed or deleted; the reader never passes a Bronze path as an interpreter argument.
4. **AC-4 — Idempotency.** Replaying the same Stop hook over the same transcript suffix does not duplicate previously emitted `llm.call` spans: a durable, run-scoped dedupe key under `.storage/` is required, keyed on the stable response identifier confirmed by E10 (a confirmar com evidência until then). A different transcript suffix, or a new run, may emit new spans.
5. **AC-5 — AGY hook-event `trace_id`.** `record_hook_event` resolves `trace_id` with this precedence: a valid `TRACEPARENT` (unchanged today), else — for a normalized AGY payload with a non-empty `conversationId` — `blake3(conversationId)` truncated to the first 32 hex chars, exactly as `tool_spans::trace_context` does. The raw `conversationId` is not added to any new field; `payload_preview` policy is unchanged.
6. **AC-6 — Join and fail-closed fallback.** For one AGY conversation, every hook event's `trace_id` equals the `traceId` of that conversation's `tool.call` spans, and both join to the same run when `TRACEPARENT` is present. With neither a valid `TRACEPARENT` nor a `conversationId`, the hook event keeps `trace_id: null` (today's behavior) and tool spans keep their existing fallback; no hook decision or exit code changes because of a missing id.
7. **AC-7 — Contracts stay stable.** `HookEvent.trace_id` remains `Option<String>`; `schemas/run_verdict.schema.json` keeps `trace_id` as `string|null`; no new required field appears in any existing schema. Any host payload contract change requires a new, explicitly numbered AC in this spec before implementation.
8. **AC-8 — Best-effort and no leakage.** Missing sinks, malformed JSONL, unreadable transcripts, absent ids and I/O errors are silent (no deny, no stderr noise that changes decisions, no panic). Transcript text, tool arguments, secrets and PII are never copied into span attributes, `payload_preview`, or reports; token counts and model names only.
9. **AC-9 — Testable evidence before any task.** Before implementation tasks are opened: (a) a synthetic transcript fixture outside Bronze exercises a Claude assistant line with cached-input counters, an `isSidechain` line and a `<synthetic>` model, asserting AC-2 and AC-4; (b) an AGY binary-hook test using `tests/fixtures/hooks/agy/*` asserts AC-5/AC-6 by comparing a hook event with its tool span; (c) the read path is asserted to open no Bronze path for writing using the existing `HG-BRONZE-READONLY` rule; (d) results of E10/E11 are appended to this spec's evidence log. These are acceptance checks for a future task, not work authorized by this draft.

## Non-Goals

- No request for a change to the Claude Code SDK or to Antigravity's hook payload; if a field is missing, hkit degrades silently (AC-8).
- No mutation, copy, reformat, compaction or commit of Bronze data: `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*`, `opencode.db` and `~/.pi/agent/sessions/*` are strictly read-only, and real transcript content is never committed to this repo.
- No change to existing hook contracts, `HookEvent` shape, OTLP naming, or `schemas/` files without a new AC (AC-7).
- No rewriting of historical `hook_events.jsonl` or existing `trace.otlp.json` under `.storage/harness/runs/`; only new appends.
- No `mise run install`, `hkit install-user`, `--approve-bots`, push, PR, or merge performed for this spec; no `.storage/` artifact is committed.
- No implementation, leaf task or cross-model review is claimed by this document. The final artifact of SPEC-H27 is an owner decision backed by this evidence plan and a cross-model review; implementation follows only if that decision opens tasks.
