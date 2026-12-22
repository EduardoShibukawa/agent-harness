---
type: Spec
id: SPEC-H54
title: Split the Context Advisory Out of loop_guard_state.rs
description: "loop_guard_state.rs reached exactly 750 lines in SPEC-H47 T03 by squeezing. Its context-budget advisory group (slot, agent/model validation, advisory text, post-hint merge, transcript usage) shares no data with the loop-guard store. Move it to its own submodule, behavior unchanged."
rag_index: false
tags: [spec, refactor, line-cap, context-budget]
related:
  - docs/specs/SPEC-H47-same-agent-handoff.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1]
---

# SPEC-H54 — Split the Context Advisory Out of `loop_guard_state.rs`

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` @ `8e2be5f`. **Owner approval:** 2026-12-08 (session 4). **Rule:** `templates/worker_brief.md` §7, "Line cap: split, never squeeze".

## 1. Context

`crates/hkit-cli/src/loop_guard_state.rs` is 750 lines, the cap. Lines 187–389 form one cohesive group with its own callers (`hook.rs`, `hook_state.rs`, `hook_stop.rs`, `hints.rs`) and its own data (transcript tail, `ContextUsage`, agent/model labels): `ContextSlot`, `validate_agent`, `validate_model`, `context_advisory`, `context_line`, `merge_post_hints`, `transcript_usage`, `read_tail`. The rest of the file is the loop-guard store and payload extraction.

## 2. Design Gate

1. New file `crates/hkit-cli/src/context_advice.rs`, wired as a submodule exactly like `shell`/`shadow_state` (`#[path = "context_advice.rs"] pub(crate) mod context_advice;` in `loop_guard_state.rs`).
2. Move the group verbatim (doc comments included). `loop_guard_state.rs` re-exports the public items (`pub(crate) use context_advice::{ContextSlot, context_advisory, context_line, merge_post_hints};`) so no caller changes. `is_compaction` and everything else stays.
3. Tests that target the moved functions stay where they are and keep passing through the re-export; no test edits.

## 3. Acceptance Criteria

- **AC-1 (the split holds).** `crates/hkit-cli/src/context_advice.rs` owns `ContextSlot`, `context_advisory`, `context_line` and `merge_post_hints`; `loop_guard_state.rs` re-exports them and stays `<= 560` lines. Cited by `crates/hkit-cli/src/loop_guard_state_tests.rs::context_advisory_is_split_out_of_the_store` (`// SPEC-H54:AC-1`), which reads both files, so a later edit that moves the advisory back or grows the store fails the build.

## 4. Non-Goals

No behavior change, no renames, no new tests, no edits to callers, no change to `loop_guard_state_tests.rs`.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1 | `crates/hkit-cli/src/loop_guard_state.rs`, new `crates/hkit-cli/src/context_advice.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

## 6. Verification

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`

## 7. Outcome

Merged 2026-12-08 (session 5): `14305e2` + `ec59df6` (the move landed as two commits: new file, then wiring). `loop_guard_state.rs` 551 lines, `context_advice.rs` 211; moved bodies identical apart from import-path qualification; no comment lost; 398 tests unchanged.

**Move record (the former AC-1).** One commit per step, `git diff --stat` touching only
`loop_guard_state.rs` and the new file, no test-file change, the same test count as the base,
`loop_guard_state.rs <= 560` lines, moved bodies byte-identical apart from the visibility needed
to compile, and no comment or blank line deleted. All of it held.

## 8. Log

- 2026-12-11: status `draft` -> `active`. The pure move had no test to cite, so the contract gate
  could never cover it. AC-1 is now the invariant a test can guard, and the byte-identical move
  record moved to §7 as evidence.
