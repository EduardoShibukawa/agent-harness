---
type: Spec
id: SPEC-H49
title: Teach the Re-Read After a Failed Edit
description: "When an edit tool fails because its old text does not match the file (248 opencode findings) or is a no-op (39), the PostToolUse hook returns one short hint that teaches the fix: re-read the exact lines and copy them verbatim, or stop retrying a change that is already applied."
rag_index: false
tags: [spec, hints, anti-loop, agentsview-a7, agentsview-a2]
related:
  - docs/specs/SPEC-H33-write-loop-guard.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H49 — Teach the Re-Read After a Failed Edit

> **Baseline:** `main` @ `15f34f8`. **Source:** AgentsView handoff items A7 and A2. The coordinator queried `~/.agentsview/sessions.db` read-only on 2026-12-08.

## 1. Context — evidence

1. **Edit misses are opencode's top friction.**
   - **248 findings** are `Could not find oldString in <file>. It must match exactly, including whitespace…`. They come from 155 sessions in `agent_harness` and 78 in `alti`, all opencode, and 235 of 248 are real work (not `feature_ab`/`egd` temp clones).
   - **39 more** are `No changes to apply: oldString and newString are identical.`, a no-op edit that is usually already applied.
2. **Today hkit says nothing useful.** The circuit breaker trips only on the third *identical consecutive* failure (`crates/hkit-core/src/hooks.rs:288`, `HG-CIRCUIT-BREAKER-3X`). `HG-LOOP-WRITE-3X` catches only identical writes. A model that retypes `oldString` from memory gets a slightly different miss each time, so neither guard fires, and it churns. AgentsView counts 940 sessions with edit churn.
3. **The fix is cheap and only fires on failure,** so it does not hit the SPEC-H25 cost precedent (hints on every edit).

## 2. Design Gate (deepest-module plan)

1. **Core (Sans-IO)** (`crates/hkit-core/src/loop_guard.rs`): add `pub fn edit_failure_hint(tool_name: &str, failure_text: &str) -> Option<(&'static str, &'static str)>`. It returns `(rule_id, text)` only for mutating edit tools (`is_mutating_tool`), and matching is ASCII case-insensitive:
   - `HG-EDIT-OLD-MISS` matches `could not find oldstring` or `oldstring not found` (opencode), `string to replace not found` (Claude), or `could not find the exact text` (Pi). Text: `[hkit] The edit's old text is not in the file. Re-read the exact lines with the Read tool (offset/limit around the target) and copy them verbatim, including indentation; do not retype from memory.`
   - `HG-EDIT-NOOP` matches `oldstring and newstring are identical` (opencode), `old_string and new_string are exactly the same` (Claude), or `replacement produced identical content` (Pi). Text: `[hkit] That edit changes nothing (old and new text are identical). The change is probably applied already; re-read the file instead of retrying.`
2. **CLI** (`crates/hkit-cli/src/hook_state.rs`, next to where `extract_post_failure_sig` feeds the circuit breaker). This is the `anti_loop` group, so the mode applies:
   - `deny`: a `HintDelivery` with `kind: "edit_failure"`, the rule id and the touched path, logged by `hook.rs:395-399`;
   - `shadow`: `(HookDecision::allow(rule, text), None)` is pushed to `shadows`. It is a hint, so it is logged as `shadow_of:"allow"` like `HG-POST-COMPACT`;
   - `off`: nothing.

   Skip it entirely when the circuit breaker tripped on the same call. The helper lives in `hints.rs` (amended 2026-12-08: `loop_guard_state.rs` is at 750 lines after SPEC-H47 T03) and runs before `merge_post_hints`, so a context advisory stays last; `hook_state.rs` gains `<= 4` lines. **Never** remove blank lines to fit.
   - **Claude failures:** `hook.rs:415-423` hardcodes `hookEventName: "PostToolUse"`, but Claude fires `PostToolUseFailure` for failed edits (`adapters/claude_settings.json:19-24`). Emit the fired event's name.
   - **opencode v2 delivery:** `appendRawResultContext` (`adapters/opencode_plugin.ts:513-522`) never writes into `raw.error`, so on a failed v2 call the hint is dropped (T02).
3. **Catalog** (`crates/hkit-core/src/feature_catalog.json`): a new `anti_loop` feature `edit_failure_hint` (surface `post`) with both rule ids, so H37/H39 telemetry maps them.
4. **Untouched:** the circuit breaker, the loop guards, the hosts' own edit tools.

## 3. Acceptance Criteria

- **AC-1 (core).** Unit tests in `crates/hkit-core/src/loop_guard.rs` (or its tests module), each with a `// SPEC-H49:AC-1` comment:
  - the opencode miss text with tool `edit` gives `HG-EDIT-OLD-MISS`;
  - the Claude text `String to replace not found in file` with tool `Edit` gives `HG-EDIT-OLD-MISS`;
  - the identical text gives `HG-EDIT-NOOP`;
  - a miss text with tool `Read` or `Bash` gives `None`;
  - an unrelated edit error gives `None`.
- **AC-2 (wiring + modes).** In `crates/hkit-cli/src/hook_tests.rs`, with `// SPEC-H49:AC-2`, a PostToolUse payload for tool `edit` whose error is the opencode miss text:
  - `features.anti_loop: deny` puts `additionalContext` with the hint on stdout and logs an event with hint `kind` `edit_failure` and id `HG-EDIT-OLD-MISS`;
  - `shadow` logs `"shadow_of":"deny"` and prints no hint;
  - `off` does neither.

  A successful edit emits nothing.
- **AC-3 (catalog).** `crates/hkit-core/src/feature_catalog_tests.rs` asserts that `edit_failure_hint` is in `anti_loop` with both rule ids (`// SPEC-H49:AC-3`).
- **AC-4 (opencode v2 delivery).** `adapters/opencode_plugin_v2.test.ts`: on a failed v2 tool call (`status: "error"`, string or object `error`), the post hint's context is appended to the error (`// SPEC-H49:AC-4`).

## 4. Non-Goals

- No pre-edit validation, forced re-read, or patch rewriting (the hosts own their edit tools).
- No churn counter (same file edited N times). It needs evidence first, per SPEC-H25.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2, AC-3 | `loop_guard.rs`, `hints.rs`, `hook_state.rs`, `hook.rs`, `hook_tests.rs`, `feature_catalog.json`, `feature_catalog_tests.rs` | SPEC-H47 T03 merged (`merge_post_hints`) |
| T02 | AC-4 | `adapters/opencode_plugin.ts`, `adapters/opencode_plugin_v2.test.ts` | — |

T01 has 3 ACs, but AC-3 is a one-entry JSON change. T02 is TypeScript only and runs in parallel.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && uv run --project data-ml pytest -q data-ml/tests -k feature_usage && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08: Antigravity review (FAIL, 3 P0): opencode v2 dropped the hint on failed calls (T02); Claude PostToolUseFailure event name; `compact_stdout` forces `ok=true`; skip when the circuit breaker trips; Pi and Claude wordings; shadow as allow; catalog-test citation.
- 2026-12-08: drafted by the coordinator from the AgentsView breakdown (`msg_31517b75af3e`) and a read-only query of `sessions.db`.
- 2026-12-11: AC-1 tests moved to `crates/hkit-core/src/loop_guard_tests.rs`, so the docs contract reads the citation; status `active`.
