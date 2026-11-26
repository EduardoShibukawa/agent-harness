---
type: Spec
id: SPEC-H16
title: Context-Budget Advisory for OpenCode, Antigravity and the Owner
description: "SPEC-H14 follow-up: the context-budget advisory also reaches OpenCode (token count sent by the plugin) and Antigravity (its own transcript, delivered by PreInvocation), and Claude's Stop shows the same line to the owner as a systemMessage."
rag_index: false
tags: [spec, hooks, context-budget, opencode, antigravity]
related:
  - docs/specs/SPEC-H14-context-budget-advisory.md
  - crates/hkit-core/src/context_budget.rs
  - crates/hkit-cli/src/loop_guard_state.rs
  - adapters/antigravity_hooks.json
  - adapters/opencode_plugin.ts
updated: 2026-11-27T03:00:00Z
horizon: V1
adrs: [ADR-H05]
status: draft
acs:
  AC-1: "`latest_context_tokens(tail)` scans lines from the end and returns the first qualifying count: a Claude assistant line as in SPEC-H14 AC-2, or an Antigravity line with `type` `PLANNER_RESPONSE` and an integer `input_tokens`, counted as `input_tokens + cache_read_tokens` (missing `cache_read_tokens` is 0); a line whose count is 0 does not qualify, and other `type` values are skipped."
  AC-2: "`normalize_hook_payload` reads `transcript_path` from `transcript_path` or `transcriptPath`; reads `context_tokens` as `Some(n)` only for a positive integer at key `context_tokens`; and maps `hook_event_name`/`hookEventName` `PreInvocation` to `HookPhaseEvent::PreInvocation` (`as_str` `pre_invocation`)."
  AC-3: "With `context_budget` set, on PostToolUse a Claude or Standard payload gets the advisory in `additionalContext` once per crossed level, counted from its transcript or, when no transcript count exists, from `context_tokens`; an Antigravity payload gets no advisory and leaves the session's `context_warned` unchanged; the exit code is 0 in every case."
  AC-4: "`hkit hook post --host antigravity` with a `PreInvocation` payload prints `{\"injectSteps\":[{\"systemMessage\":{\"systemMessage\":T,\"metadata\":{\"user_markdown\":T}}}]}` when its `transcriptPath` count crosses a new level (T is the SPEC-H14 advisory text) and `{}` otherwise (no budget, no transcript, no new level), always exits 0, and does not run the loop guard, hints, JIT refresh or post checks; `adapters/antigravity_hooks.json` has a `PreInvocation` entry with that command."
  AC-5: "On Stop for a Claude host, when the normal render is `{}` with exit 0 and the owner level (`context_shown`, separate from `context_warned`) crosses a new level, the output is `{\"systemMessage\": T}` instead; deny, `HG-STOP-UNSATISFIED` and other hosts render exactly as before; a compaction resets `context_shown` to 0."
---

# SPEC-H16 — Context-Budget Advisory for OpenCode, Antigravity and the Owner

> **Baseline:** `main` @ `f1bb42f` (SPEC-H15 merged). **Horizon:** V1. **Source:** SPEC-H14 Non-Goals ("a follow-up spec adds them after this one is measured") and the owner's go-ahead on 2026-11-26. **Measured:** the SPEC-H14 advisory fired in 2 Claude sessions of this repo (`context_warned: 1`, 60% of 300k), and one of them ended in the handoff that started the next coordinator session.

## 1. Problem

SPEC-H14 only reads Claude transcripts, and only the agent sees the line:

1. **OpenCode** sends no `transcript_path`. Its plugin already tracks the context size per session (`lastInBySess` in `adapters/opencode_plugin.ts`, from `message.updated` `info.tokens`: `input + cache.read + cache.write`), but never passes it to hkit.
2. **Antigravity** sends `transcriptPath` (camelCase, every hook; `strings agy` hook contract) pointing at `~/.gemini/antigravity-cli/brain/<conversationId>/.system_generated/logs/transcript.jsonl`, whose `PLANNER_RESPONSE` lines carry `input_tokens` and `cache_read_tokens` (separate counters: e.g. `2725 + 347666`). hkit reads only `transcript_path`, and its PostToolUse output must be `{}`: agy has no `additionalContext`. Context reaches the agy model only through `PreInvocation` `injectSteps` `systemMessage`; `metadata.user_markdown` also shows it to the user. Gemini spec reviews in this repo reached about 350k tokens of context.
3. **The owner** does not see the advisory: it goes to the agent's `additionalContext` only. Claude's Stop output accepts `systemMessage`, which is shown to the user.

## 2. Target Behavior

### 2.1 Core (AC-1, AC-2)

- `context_budget::latest_context_tokens` gains the Antigravity line shape (AC-1). One function serves both hosts; the Claude branch is unchanged.
- `NormalizedHookPayload`: `transcript_path` = `first_str(value, &["transcript_path", "transcriptPath"])`; new `context_tokens: Option<u64>` (`value.get("context_tokens").and_then(Value::as_u64).filter(|n| *n > 0)`); `HookPhaseEvent::PreInvocation` from `event_name` `PreInvocation` (AC-2).
- `LoopGuardState` gains `#[serde(default)] context_shown: u8`; `reset_session` zeroes it next to `context_warned`.

### 2.2 CLI (AC-3, AC-4, AC-5)

- `loop_guard_state.rs`: `pub(crate) enum ContextSlot { Agent, Owner }` and `pub(crate) fn context_line(repo: &Path, session: &str, norm: &NormalizedHookPayload, slot: ContextSlot) -> Option<String>`, which replaces `context_advisory` (one caller today). It loads `crate::config::load_harness_config(repo).ok().flatten()?.context_budget?`; counts from `norm.transcript_path` with the SPEC-H14 tail read (metadata `is_file`, read-only open, 256 KiB then 2 MiB), falling back to `norm.context_tokens`; then, inside one `with_session_store` closure, calls `advise` with `context_warned` (Agent) or `context_shown` (Owner) and stores the new level in that same field.
- `hook_state.rs` (739 lines, budget 750): the `context_line` block becomes one call `context_line(repo, &session, n, ContextSlot::Agent)` for a `norm` that is not a compaction and whose `host` is not `HostKind::Agy`; the config load moves into `context_line`. Net line change must be <= 0.
- `hook.rs` `dispatch_post`: right after the compaction early return, when `host_kind(host, payload) == HostKind::Agy` and `norm.event == HookPhaseEvent::PreInvocation`, print `agy_invocation_output(context_line(&root, &session, n, ContextSlot::Agent).as_deref())` and return 0. `session` is derived as the compaction branch does (`session_id`, else `"default"`). No hook event is recorded (PreInvocation fires before every model call). New pure `pub(crate) fn agy_invocation_output(text: Option<&str>) -> Value` builds the AC-4 JSON or `{}`.
- `hook.rs` `dispatch_stop`: for `HostKind::Claude`, compute `stop_render(&decision, hk)`; when it is `(Some({}), 0)`, ask `context_line(&root, &session, n, ContextSlot::Owner)` and print `{"systemMessage": T}` when it returns a line. New pure `pub(crate) fn stop_with_context(out: Option<Value>, code: u8, hk: HostKind, text: Option<&str>) -> Option<Value>` holds that rule so it is testable; every other path still calls `emit_stop`. A deny keeps exit 2 and no stdout.

### 2.3 Adapters

- `adapters/antigravity_hooks.json`: append `"PreInvocation": [{"type": "command", "command": "hkit hook post --host antigravity --require-harness-yaml", "timeout": 5}]` after `Stop` (append-only: agy trust keys are positional). The file stays <= 50 lines.
- `adapters/opencode_plugin.ts` `tool.execute.after`: the post payload gains `context_tokens: lastInBySess.get(input.sessionID || "__root")` (absent when unknown). `lastInBySess` is filled from `message.updated` only while a tracer exists; that event handler stops returning early on `!tracer` for the `maybeCompact`/size bookkeeping, and still skips `tracer.llmUsage` without one.

### 2.4 Bronze

`~/.gemini/antigravity-cli/brain/*` is Bronze (invariant 1). The read is the same as SPEC-H14 3.4 for Claude: the path the host itself sent, `metadata().is_file()` first, one read-only `File::open`, a bounded tail, no write handle. T04 adds Antigravity to the ADR-H05 consequence line written for SPEC-H14. OpenCode needs no Bronze read: the plugin sends the number.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/context_budget.rs` (AC-1), `crates/hkit-core/src/context_budget_tests.rs` (one table test, preceded by `// SPEC-H16:AC-1`: an agy line, a missing `cache_read_tokens`, a 0-count agy line before a real Claude line, a Claude line after an agy line (last wins), a `GENERIC` line), `crates/hkit-core/src/hook_payload.rs` (AC-2, and its inline `mod tests` gains one test preceded by `// SPEC-H16:AC-2`: both path spellings, `context_tokens` `0`, `-1`, `"5"` and `120000`, `PreInvocation` in both key spellings), `crates/hkit-core/src/loop_guard.rs` (`context_shown`, `reset_session`, with one assertion added to its existing `reset_session` test) | AC-1, AC-2 | — | `cargo test -p hkit-core context_budget && cargo test -p hkit-core hook_payload && cargo test -p hkit-core loop_guard && cargo clippy -p hkit-core --all-targets -- -D warnings` |
| **T02** | `crates/hkit-cli/src/loop_guard_state.rs` (`ContextSlot`, `context_line`), `crates/hkit-cli/src/hook_state.rs` (one call, 2.2), `crates/hkit-cli/src/hook.rs` (PreInvocation path, Stop path, two pure helpers), `crates/hkit-cli/src/hook_state_tests.rs` (one test `context_budget_other_hosts`, preceded by `// SPEC-H16:AC-3`: temp repo with `context_budget: {tokens: 1000, warn_at: [0.5]}`; a Standard payload with `context_tokens: 900` and no transcript warns once then not again; a Claude payload whose transcript count wins over `context_tokens`; an agy payload (`conversationId`, `transcriptPath` to an agy-shaped file) gets no `additionalContext` and `context_warned` stays 0), `crates/hkit-cli/src/hook_tests.rs` (one test `agy_pre_invocation_advisory`, preceded by `// SPEC-H16:AC-4`: `agy_invocation_output` for `Some`/`None` equals the AC-4 JSON / `{}`; `dispatch_post` with an agy PreInvocation payload returns 0 and sets `context_warned` to 1, a second call leaves it at 1, a payload without a transcript returns 0; the transcript is byte-identical; and one test `claude_stop_owner_context`, preceded by `// SPEC-H16:AC-5`: `stop_with_context` returns `{"systemMessage": T}` only for `(Some({}), 0, Claude, Some(T))` and the input unchanged for deny, `HG-STOP-UNSATISFIED`, Codex, Agy and `None`; `context_line` with `Owner` does not change `context_warned` and vice versa; `reset_session` zeroes `context_shown`) | AC-3, AC-4, AC-5 | T01 | `cargo test -p hkit-cli context_budget && cargo test -p hkit-cli agy_pre_invocation && cargo test -p hkit-cli claude_stop_owner && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings`; `hook_state.rs` <= 739 lines formatted |
| **T03** | `adapters/antigravity_hooks.json` (2.3), `crates/hkit-cli/src/hints_tests.rs` (`antigravity_hooks_template_contract` gains `("PreInvocation", "post")`, preceded by `// SPEC-H16:AC-4`), `adapters/opencode_plugin.ts` (2.3), `adapters/opencode_plugin.test.ts` (one test: after a `message.updated` with `tokens: {input: 1500, cache: {read: 20000, write: 0}}`, the `tool.execute.after` post payload has `context_tokens: 21500`; without a prior event it has no `context_tokens` key) | AC-4 | — | `cargo test -p hkit-cli antigravity_hooks_template && bun test adapters/opencode_plugin.test.ts` |
| **T04** | Coordinator: `docs/tasks/SPEC-H16/*`, this spec (`status: active`, log), `docs/INDEX.md`, ADR-H05 consequence line (2.4); rebuild and reinstall `hkit`, then `hkit install-user`; section 5 | — | T01, T02, T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `hook_state.rs` 739, `hook.rs` 699, `loop_guard_state.rs` 460, `hook_payload.rs` 670, `loop_guard.rs` 489, `context_budget.rs` 93, `hints_tests.rs` 409, `adapters/antigravity_hooks.json` 42; every file stays <= 750 formatted.

## 4. Non-Goals

- No Codex or Pi source (Codex rollouts and Pi sessions have other shapes); they get the advisory only if their payload already has a Claude-shaped `transcript_path`.
- No OpenCode or Antigravity owner line at Stop: neither Stop contract shows a message to the user without forcing a continuation (agy's `PreInvocation` `user_markdown` already shows it).
- No new advisory text for Orca workers; no deny anywhere; no change to `warn_at` semantics or the config schema.
- No reading of `opencode.db` or `transcript_full.jsonl`.

## 5. Verification (T04)

With the reinstalled `hkit` and in a temp repo with `context_budget: {tokens: 1000, warn_at: [0.5]}`: (1) a copy of a real agy `transcript.jsonl` tail as `transcriptPath` in an agy `PreInvocation` payload prints the `injectSteps` JSON once and `{}` the second time, exit 0, and the live file's hash is unchanged; (2) a Claude Stop payload with a transcript copy and a clean tree prints `{"systemMessage": ...}` once; (3) an OpenCode-shaped Standard PostToolUse payload with `context_tokens: 900` prints the advisory in `additionalContext`. After `hkit install-user`, `~/.gemini/config/hooks.json` `hkit.PreInvocation` exists and the foreign `orca-status` keys are unchanged.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T03 | `opencode/hy4-flash-free` |
| 2 | T02 | `opencode/hy4-flash-free` |
| 3 | T04 (coordinator) | — |
