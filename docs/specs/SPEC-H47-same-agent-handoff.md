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
status: draft
acs: [AC-1, AC-2, AC-3, AC-4, AC-5, AC-6]
---

# SPEC-H47 — Same-Agent, Same-Model Handoff

> **Baseline:** `main` @ `15f34f8` (branch `EduardoShibukawa/analisar-estado-agent-harness` for the spec). **Owner report (2026-12-08):** an automatic handoff opens Claude, when it should continue with the agent and model that were running.

## 1. Context — evidence

1. **The advisory names no target.** `advise` (`crates/hkit-core/src/context_budget.rs:202-229`) ends with `Write .storage/handoff/HANDOFF.md and continue in a new session.` The agent that reads it picks the next session on its own.
2. **Orca's handoff default drops the model.** The `orca-cli` skill says: use the agent the user named, else the user's **default** agent (`orca agent installed --json`; today `freebuff`). Pass `--model` only if the user named one. So a handoff never inherits the model, and it inherits the agent only when the handing-off agent passes it explicitly.
3. **hkit already knows both values.**
   - **Agent:** Orca exports `ORCA_AGENT` (e.g. `claude`) to the agent process, and hook children inherit it.
   - **Model:** it reaches `context_line` (`crates/hkit-cli/src/loop_guard_state.rs:197-243`). For Claude it comes from the transcript (`transcript_usage`); for opencode, from `context_model` (`adapters/opencode_plugin.ts:412-419`).
4. **Pi sends no context usage.** `adapters/pi_extension.ts` reports neither `context_tokens` nor `context_model`, so `context_line` returns `None` (`loop_guard_state.rs:207-215`). Pi sessions never get the advisory, and Pi is the current worker agent.
5. **The handoff fires far too late (owner report, 2026-12-08).** `window_for` (`crates/hkit-core/src/context_budget.rs:177-200`) uses the reported window first, then `windows`, then `BUILTIN_WINDOWS` (1M for every Claude and Gemini model, `:57-67`), and only then the configured `tokens`. So with `harness.yaml` `context_budget: {tokens: 300000, warn_at: [0.5, 0.8]}`, a 1M-window session is first warned at ~500k. Session stores in the agent-harness worktrees (`.storage/state/sessions/*/loop_guard.json`, 2026-12-08) show `context_warned` > 0 in only 10 of 155 sessions. AgentsView: 133 sessions > 200k tokens, 0.71 compactions per session, recommendation "summarize before 150k".
6. **No telemetry.** The advisory travels on a `loop_guard`-kind hint (`hook_state.rs:248-262`), and `hook.rs:395-399` drops `loop_guard` hints from the event log. So whether it fired cannot be measured from `hook_events.jsonl`.

## 2. Design Gate (deepest-module plan)

1. **Core (Sans-IO).** `advise` gains `continue_with: Option<(&str /*agent*/, &str /*model*/)>`. When `Some`, the last sentence becomes:

   `Write .storage/handoff/HANDOFF.md, then continue with the SAME agent and model: orca agent launch --agent <agent> --model <model> --prompt "Read .storage/handoff/HANDOFF.md and continue." Do not switch agent or model.`

   When `None`, today's text stays. The whole advisory stays `<= 400` chars.
2. **CLI.** `context_line` reads `ORCA_AGENT` (trimmed, non-empty) and passes it with the session model when both are known. Agent ids are not validated beyond `[A-Za-z0-9._-]+`, and model ids beyond `[A-Za-z0-9._:/@-]+`. Anything else gives `None`, so no shell injection reaches the suggested command.
3. **Pi.** `adapters/pi_extension.ts` sends `context_tokens` (the latest input-token count it already tracks for spans, `pi_extension.ts:~362`) and `context_model` in the `provider/id` form Orca's `--model` takes for Pi, on its post hook. It does this the way `opencode_plugin.ts:412-419` does.
4. **Effective budget = min(configured `tokens`, model window).** `window_for` keeps its resolution order for the window, then returns `min(window, budget.tokens)` as the advisory base. The label says which one bound, e.g. `40% of 300000 budget (window 1000000 for claude-opus-5-5)`. A small-window model is still warned against its real window.
5. **Default trigger 40%.** This repo's `harness.yaml` becomes `warn_at: [0.4, 0.8]`. The first level (40%) carries the handoff instruction. The second (80%) repeats it as `overdue`. The `validate` rules (`context_budget.rs:20-45`) are unchanged.
6. **Logged.** The context advisory gets its own hint kind `context_budget` (id `HG-CONTEXT-BUDGET-<level>`). It is logged in the post event's `hint` field like other hints, and it is not dropped with `loop_guard`.
7. **Untouched:** the post-compaction capsule and every other hint.

## 3. Acceptance Criteria

- **AC-1 (target named).** Unit tests in `crates/hkit-core/src/context_budget_tests.rs`:
  - `advise(.., Some(("pi", "nvidia/nvidia/nemotron-3-ultra-550b-a55b")))` contains `--agent pi --model nvidia/nvidia/nemotron-3-ultra-550b-a55b` and `Do not switch agent or model`.
  - With `None`, the text equals today's text byte for byte.
  - Every variant is `<= 400` chars.
- **AC-2 (CLI wiring, injection-safe).** A test in `crates/hkit-cli/src/loop_guard_state_tests.rs` sets `ORCA_AGENT=claude` with a Claude transcript fixture, and the advisory names `--agent claude --model <transcript model>`. With `ORCA_AGENT` unset, or set to `claude; rm -rf ~`, it shows today's text.
- **AC-3 (Pi reports usage).** `adapters/pi_extension.test.ts`: after an LLM response with usage, the next post-hook payload carries `context_tokens` and `context_model`. `bun test adapters/` passes.
- **AC-5 (40% of the capped budget).** Tests in `context_budget_tests.rs`, with `tokens: 300000, warn_at: [0.4, 0.8]`:
  - model `claude-opus-5-5` (built-in 1M): no advisory at 119_999 tokens, level 1 at 120_000, level 2 at 240_000;
  - a reported window of 128_000: level 1 at 51_200 (the window binds);
  - the text names the bound, as in §2.4.
- **AC-6 (logged).** In `crates/hkit-cli/src/hook_tests.rs`, a post hook crossing 40% writes an event whose `hint` has `kind` `context_budget` and `id` `HG-CONTEXT-BUDGET-1`, even when a loop-guard warning fires on the same call.
- **AC-4 (docs).** `docs/specs/SPEC-H16-context-budget-on-all-hosts.md` §log notes Pi is now covered. `AGENTS.md` is unchanged.

## 4. Non-Goals

- No automatic launch from hkit: hkit only names the command, and the agent (or owner) runs it.
- No effort/thinking level in the command (no host reports it today); no change to Orca or its skills.
- No change to the capsule or to `BUILTIN_WINDOWS` values; no automatic compaction.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-core/src/context_budget.rs`, `crates/hkit-core/src/context_budget_tests.rs`, `crates/hkit-cli/src/loop_guard_state.rs`, `crates/hkit-cli/src/loop_guard_state_tests.rs` | — |
| T03 | AC-5, AC-6 | `crates/hkit-core/src/context_budget.rs` (`window_for`), `crates/hkit-core/src/context_budget_tests.rs`, `crates/hkit-cli/src/hook_state.rs` (`:248-262` hint kind only), `crates/hkit-cli/src/hook_tests.rs`, `harness.yaml` (`warn_at`) | T01 merged (same files) and SPEC-H45 T02 merged (`hook_state.rs`) |
| T02 | AC-3, AC-4 | `adapters/pi_extension.ts`, `adapters/pi_extension.test.ts`, `docs/specs/SPEC-H16-context-budget-on-all-hosts.md` | SPEC-H45 T02 merged (it also edits `pi_extension.ts`) |

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && bun test adapters/ && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08: owner asked for the handoff at 40% of the context budget. Added §1.5-1.6, §2.4-2.6, AC-5/AC-6 and T03.
- 2026-12-08: drafted by the coordinator after the owner's report. Queued behind SPEC-H45 T02 and SPEC-H46 T01; cross-model review before dispatch.
