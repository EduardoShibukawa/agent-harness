---
type: Spec
id: SPEC-H47
title: Same-Agent, Same-Model Handoff
description: "When the context-budget advisory tells an agent to continue in a new session, name the agent and model to continue with (the ones running now) and the exact Orca command, so a handoff never silently switches to another agent or the default model; make the handoff fire at 40% of an effective budget capped by the configured tokens; log every advisory; and make Pi sessions report context usage so they get the advisory at all."
rag_index: false
tags: [spec, context-budget, handoff, orca, pi]
related:
  - docs/specs/SPEC-H14-context-budget-advisory.md
  - docs/specs/SPEC-H16-context-budget-on-all-hosts.md
  - docs/specs/SPEC-H19-laya-cold-start-and-model-context-windows.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-5, AC-6]
---

# SPEC-H47 — Same-Agent, Same-Model Handoff

> **Baseline:** `main` @ `15f34f8` (branch `EduardoShibukawa/analisar-estado-agent-harness` for the spec). **Owner report (2026-12-08):** an automatic handoff opens Claude, when it should continue with the agent and model that were running.

## 1. Context — evidence

1. **The advisory names no target.** `advise` (`crates/hkit-core/src/context_budget.rs:202-229`) ends with `Write .storage/handoff/HANDOFF.md and continue in a new session.` The agent that reads it picks the next session on its own.
2. **Orca's handoff default drops the model.** The `orca-cli` skill says: use the agent the user named, else the user's **default** agent (`orca agent installed --json`; today `freebuff`). Pass `--model` only if the user named one. So a handoff never inherits the model, and it inherits the agent only when the handing-off agent passes it explicitly.
3. **hkit already knows both values.**
   - **Agent:** Orca itself does **not** export `ORCA_AGENT` (review r1, verified on Orca 1.4.293). `hkit run wrap` sets it (`crates/hkit-cli/src/run_wrap.rs:244`), through the agent shim (`adapters/agent_shim.ts:161`), only when `ORCA_AGENT_SESSION_ID` is set, `harness.yaml` is found upward and the agent is one of the 5 shimmed CLIs (`agent_shim.rs:29-64`). Antigravity is never shimmed (`agent_shim.rs:168`). The hook's own `--host` is the fallback inside Orca.
   - **Model:** it reaches `context_line` (`crates/hkit-cli/src/loop_guard_state.rs:197-243`). For Claude it comes from the transcript (`transcript_usage`); for opencode, from `context_model` (`adapters/opencode_plugin.ts:412-419`).
4. **Pi sends no context usage.** `adapters/pi_extension.ts` reports neither `context_tokens` nor `context_model`, so `context_line` returns `None` (`loop_guard_state.rs:207-215`). Pi sessions never get the advisory, and Pi is the current worker agent.
5. **The handoff fires far too late (owner report, 2026-12-08).** `window_for` (`crates/hkit-core/src/context_budget.rs:177-200`) uses the reported window first, then `windows`, then `BUILTIN_WINDOWS` (1M for every Claude and Gemini model, `:57-67`), and only then the configured `tokens`. So with `harness.yaml` `context_budget: {tokens: 300000, warn_at: [0.5, 0.8]}`, a 1M-window session is first warned at ~500k. Session stores in the agent-harness worktrees (`.storage/state/sessions/*/loop_guard.json`, 2026-12-08) show `context_warned` > 0 in only 10 of 155 sessions. AgentsView: 133 sessions > 200k tokens, 0.71 compactions per session, recommendation "summarize before 150k".
6. **No telemetry.** The advisory travels on a `loop_guard`-kind hint (`hook_state.rs:248-262`), and `hook.rs:395-399` drops `loop_guard` hints from the event log. So whether it fired cannot be measured from `hook_events.jsonl`.

## 2. Design Gate (deepest-module plan)

1. **Core (Sans-IO).** `advise` gains `continue_with: Option<(&str /*agent*/, &str /*model*/)>`. When `Some`, the last sentence becomes:

   `Write .storage/handoff/HANDOFF.md, then continue with the SAME agent and model: orca agent launch --agent <agent> --model <model> --prompt "Read .storage/handoff/HANDOFF.md and continue." Do not switch agent or model.`

   When `None`, today's text stays. When `continue_with` is `Some((_, m))` and the window label equals `m`, the first sentence drops ` for <label>` (the command already names the model). If the result still exceeds 400 chars, today's text is used. The advisory is always `<= 400` chars.
2. **CLI.** `context_line` gains `host_agent: Option<&str>`. The three callers pass the agent id implied by their host, and only inside Orca (`ORCA_WORKSPACE_ID`, `ORCA_TERMINAL_HANDLE` or `ORCA_AGENT_SESSION_ID` set):
   - `hook_state.rs:237`, `HostKind::Claude`: `claude`;
   - `hook_stop.rs:111`: the same mapping from its host;
   - `hook.rs:373` (Antigravity): `None`, because Antigravity model ids such as `gemini-4-hydrogen-high` are unverified against `--model` (§4).

   The agent is `ORCA_AGENT` if valid, else `host_agent`. Validation:
   - **agent:** `1..=32` chars, first char ASCII alphanumeric, all chars in `[A-Za-z0-9._-]`;
   - **model:** `1..=128` chars, not `unknown`, first char ASCII alphanumeric, all chars in `[A-Za-z0-9._:/@-]`.

   Anything else gives `None`. No shell metacharacter and no leading `-` (flag injection) can reach the suggested command.
3. **Pi.** `adapters/pi_extension.ts` sends `context_tokens`, `context_model` and `context_window` on its `tool_result` post hook, the way `opencode_plugin.ts:412-419` does. The values come from:
   - first, `ctx.getContextUsage()` (`{tokens, contextWindow}`; `tokens` is null after compaction) and `ctx.model` (`{provider, id, contextWindow}`; Pi 1.8.0 extension API);
   - else, per-session state captured in `message_end(ev, ctx)` **before** its `!tracer`/`!id` early returns, using `input + cacheRead + cacheWrite` from the assistant message's `usage`.

   The model is **always** `${provider}/${id}`, even when `id` already contains `/`: NVIDIA ids are `nvidia/nemotron-…`, so the result is `nvidia/nvidia/nemotron-…`. `unknown` is omitted. `session_compact` clears the cached tokens.
4. **Effective budget = min(configured `tokens`, model window).** `window_for` keeps its resolution order for the window, then returns `min(window, budget.tokens)` as the advisory base. The label says which one bound, e.g. `40% of 300000 budget (window 1000000 for claude-opus-5-5)`. A small-window model is still warned against its real window. This **amends SPEC-H19**: `tokens` becomes a ceiling as well as the fallback, and explicit `windows` entries are capped too. The SPEC-H19 tests at `context_budget_tests.rs:403-434` and `loop_guard_state_tests.rs:332-409` are updated on purpose.
5. **Default trigger 40%.** This repo's `harness.yaml` becomes `warn_at: [0.4, 0.8]`. The first level (40%) carries the handoff instruction. The last level repeats it prefixed `Overdue: `, but only when `warn_at` has more than one entry. The `validate` rules (`context_budget.rs:20-45`) are unchanged.
6. **Logged.** The context advisory gets its own hint kind `context_budget` (id `HG-CONTEXT-BUDGET-<level>`). It is logged in the PostToolUse event's `hint` field like other hints, and it is not dropped with `loop_guard`. When another hint co-fires, its text stays first. Antigravity PreInvocation and the Claude Stop owner line keep not logging (SPEC-H16 AC-4).
7. **Untouched:** the post-compaction capsule and every other hint.

## 3. Acceptance Criteria

- Every AC is cited in its tests as `// SPEC-H47:AC-N` (contract gate, `crates/hkit-core/src/contract.rs:490-507`).
- **AC-1 (target named).** Unit tests in `crates/hkit-core/src/context_budget_tests.rs`:
  - `advise(.., Some(("pi", "nvidia/nvidia/nemotron-3-ultra-550b-a55b")))` contains `--agent pi --model nvidia/nvidia/nemotron-3-ultra-550b-a55b` and `Do not switch agent or model`.
  - With `None`, the text equals today's text byte for byte.
  - Every variant is `<= 400` chars, including `reported_window = Some(1_000_000)` with a 60-char model and agent `antigravity` (label equals model, so ` for <label>` is dropped).
- **AC-2 (CLI wiring, injection-safe).** A test in `crates/hkit-cli/src/loop_guard_state_tests.rs` sets `ORCA_AGENT=claude` with a Claude transcript fixture, and the advisory names `--agent claude --model <transcript model>`. With `ORCA_AGENT` unset and no `host_agent`, with `ORCA_AGENT` set to `claude; rm -rf ~` or `--focus`, or with the model `unknown`, `--surface` or missing, it shows today's text. With `ORCA_AGENT` unset, `host_agent = Some("claude")` and `ORCA_WORKSPACE_ID` set, it names `--agent claude`.
- **AC-3 (Pi reports usage).** `adapters/pi_extension.test.ts`:
  - a `message_end` with no `responseId`, `provider:"nvidia"`, `model:"nvidia/nemotron-3-ultra-550b-a55b"` and usage `{input:100, output:10, cacheRead:200, cacheWrite:50}` makes the next `tool_result` post carry `context_tokens: 350` and `context_model: "nvidia/nvidia/nemotron-3-ultra-550b-a55b"`;
  - `ctx.getContextUsage()` and `ctx.model` supply `context_tokens`, `context_model` and `context_window`;
  - `session_compact` clears the cached tokens;
  - with no usage, all three fields are omitted.

  `bun test adapters/` passes. `docs/specs/SPEC-H16-context-budget-on-all-hosts.md` `## 6. Execution Log` notes that Pi is covered.
- **AC-5 (40% of the capped budget).** Tests in `context_budget_tests.rs`, with `tokens: 300000, warn_at: [0.4, 0.8]`:
  - model `claude-opus-5-5` (built-in 1M): no advisory at 119_999 tokens, level 1 at 120_000, level 2 at 240_000;
  - a reported window of 128_000: level 1 at 51_200 (the window binds);
  - the text names the bound, as in §2.4.
- **AC-6 (logged).** In `crates/hkit-cli/src/hook_tests.rs`, a post hook crossing 40% writes an event whose `hint` has `kind` `context_budget` and `id` `HG-CONTEXT-BUDGET-1`, even when a loop-guard warning fires on the same call.

## 4. Non-Goals

- No automatic launch from hkit: hkit only names the command, and the agent (or owner) runs it.
- No effort/thinking level in the command (no host reports it today); no change to Orca or its skills.
- Antigravity gets no `--agent/--model` suggestion until its model ids are verified against `orca agent launch --model` (follow-up). Unwrapped Pi/opencode sessions outside Orca keep today's text.
- No change to the capsule or to `BUILTIN_WINDOWS` values; no automatic compaction.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-core/src/context_budget.rs`, `crates/hkit-core/src/context_budget_tests.rs`, `crates/hkit-cli/src/loop_guard_state.rs`, `crates/hkit-cli/src/loop_guard_state_tests.rs`, call sites only in `hook.rs:373`, `hook_state.rs:237`, `hook_stop.rs:111` | SPEC-H45 T02 merged (`hook_state.rs`) |
| T03 | AC-5, AC-6 | `crates/hkit-core/src/context_budget.rs`, `context_budget_tests.rs`, `crates/hkit-cli/src/loop_guard_state.rs` (`context_advisory`), `loop_guard_state_tests.rs`, `hook_state.rs`, `hook_tests.rs`, `feature_catalog.json`, `harness.yaml` (`warn_at`) | T01 merged (same files) and SPEC-H45 T02 merged (`hook_state.rs`) |
| T02 | AC-3 | `adapters/pi_extension.ts`, `adapters/pi_extension.test.ts`, `docs/specs/SPEC-H16-context-budget-on-all-hosts.md` | SPEC-H45 T02 merged (it also edits `pi_extension.ts`) |

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && bun test adapters/ && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08: second review pass on T03 (at `d1a5840`): `window_for` stays unchanged (base computed in `advise`); literal ids through `rule_id_for_level` (the catalog phantom-id test); a dedicated `context_budget` catalog feature; the merge loop moves to `merge_post_hints` so `hook_state.rs` stays under 750 lines across H45 T02, H47 T01/T03 and H49 T01.
- 2026-12-08: Antigravity review of the T03 amendment (`4fe5402`): FAIL (3 P0, 4 P1, 2 P2). Applied: the SPEC-H19 tests are updated on purpose; `context_advisory` returns the level; Overdue only with more than one threshold and a 400-char fallback; advisory-last merge order; AC citations; a PostToolUse Claude fixture. When context_budget overwrites a co-fired loop_guard hint, the OTel span shows `loop_warned=false`, which is accepted.
- 2026-12-08: Antigravity review r1 of `2d987ef`: T01 FAIL, T02 FAIL (3 P0, 8 P1, 4 P2). Applied: the ORCA_AGENT premise was false, so `host_agent` is the fallback; label dedup and length bounds; flag and `unknown` rejection; AC-4 folded into AC-3 (contract gate); Pi `ctx.getContextUsage()` and `message_end` early returns; `provider/id` joining; compaction clears the cache. T03 (the 40% amendment) was not part of r1.
- 2026-12-08: owner asked for the handoff at 40% of the context budget. Added §1.5-1.6, §2.4-2.6, AC-5/AC-6 and T03.
- 2026-12-08: drafted by the coordinator after the owner's report. Queued behind SPEC-H45 T02 and SPEC-H46 T01; cross-model review before dispatch.
