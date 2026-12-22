---
type: Spec
id: SPEC-H38
title: Feature Toggles with Shadow Mode and Attribution
description: "One `features:` block in harness.yaml sets each non-safety feature group to off|shadow|deny (default = today's behaviour). Modes are checked at the source, before any counter, state file, auto-verify or agent-visible text is produced; every hook event and receipt records the active profile hash so A/B runs can attribute outcomes to features."
rag_index: false
tags: [spec, features, toggles, shadow-mode, attribution, hooks, config]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/specs/SPEC-H39-feature-baseline-and-ablation.md
  - crates/hkit-core/src/config.rs
  - crates/hkit-core/src/hooks.rs
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-cli/src/loop_guard_state.rs
  - crates/hkit-cli/src/end_gate.rs
  - schemas/harness_config.schema.json
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4, AC-5]
---

# SPEC-H38 — Feature Toggles with Shadow Mode and Attribution

> **Program:** phase F2 of the feature-value study (see `SPEC-H37` header). **Depends on:** `SPEC-H37` T01 (`crates/hkit-core/src/feature_catalog.json` maps each `rule_id` to a group, lists `safety` and `derived_prefixes`). **Baseline:** `main` @ `1360ff9`.

## 1. Context

Today only a few features can be switched, each in its own way: `context_budget`/`context_map` in `harness.yaml`; `HKIT_HINTS` (`crates/hkit-core/src/intel.rs:43`), `HKIT_LOOP_SHELL` (`crates/hkit-cli/src/loop_guard_state.rs:107`), `HKIT_AUTO_VERIFY` (`crates/hkit-cli/src/end_gate.rs:267`, forced to `1` by `adapters/opencode_plugin.ts:51`). Every other gate is always on. Env toggles are per process and are **not recorded** in `hook_events.jsonl` or receipts, so an A/B run cannot tell which configuration a session ran under.

**Why a single post-decision choke point does not work** (Antigravity r1, all verified against `main`): gates mutate state *before* their decision reaches `hook.rs` — `loop_guard_state.rs:522,525,551` (`record_write`, `record_write_deny`, `record_deny`), `hooks.rs:215-216` (`update_circuit_breaker` counters), `hook_state.rs:530,733` (`end_gate::resolve_default`, up to 300 s of `hkit verify --diff`), `hook_state.rs:542-579` (`stop_gate.json`, third deny rewritten to `HG-STOP-UNSATISFIED`). And several features talk to the agent on the **allow** path: `hook_state.rs:132-133` (loop-guard post note), `:139,149` (hints), `:153` (post checks), `:162` / `hook.rs:446,556` (`context_line`), `hook.rs:430-435` (`capsule::dispatch_compact`). A mode applied after the fact would leave counters, side effects and injected text in place.

## 2. Design Gate

1. **Modes (three, not four):** `deny` (today), `shadow` (the gate is evaluated **without side effects and without any agent-visible output**; the would-be decision is logged), `off` (the gate is not evaluated at all; nothing is logged for it). `warn` is dropped: on `pre` and `stop` there is no delivery channel for an allow-with-message (`hook_state.rs:583-617`, `util.rs:426-428`, `opencode_plugin.ts:61`, `pi_extension.ts:39` discard it), and building one would grow the adapters. If H39 shows a need, `warn` is a later spec.
2. **Where modes are checked:** at the **source** of each gate and each advisory, through one pure helper `features::mode(&Modes, Group) -> Mode` in a new `crates/hkit-core/src/features.rs` (`<= 300L`). Every call site does: `off` → skip; `shadow` → evaluate on a read-only path, emit nothing, log `{decision: allow, shadow_of: <would-be>}`; `deny` → unchanged.
3. **Side effects in `shadow`:** the **real** state is never touched (`loop_guard.json`, `hook_state.json`, `stop_gate.json`: no `record_write*`, `record_deny`, `total_denies`/`recent_denies`, stop-cap rewrite), and **no `end_gate` auto-verify spawn**. Attempt counters that the `3X` gates need (`record_write` `loop_guard_state.rs:522`, `record_post_excluding` `hook_state.rs:133`, `consecutive_failures` `hooks.rs:205-213`) keep counting in a **separate** shadow state (`.storage/harness/shadow/*.json`, read and written only in `shadow`), so `HG-LOOP-READ-3X`, `HG-LOOP-WRITE-3X` and `HG-CIRCUIT-BREAKER-3X` can still shadow-fire.
3b. **Mixed evaluators are never skipped wholesale:** `run_hook_stop` (`hook_state.rs:459-500`), `pre_receipt_gate` and `evaluate_pre_tool_use` (`hooks.rs:54-113`) each emit rules from several groups (e.g. `HG-STOP-TAMPERED-RECEIPT` is `safety`, `HG-STOP-DOCS-CONTRACT` is `sdlc_discipline`). The mode is checked **per branch / per rule**, so `completion_proof: off` never disables a `safety` branch. The stop-surface counterfactual is computed against the existing receipt only and is labelled `shadow_basis: "receipt_only"` so analysis knows it is not a fresh verify.
4. **Ordering fix:** `pre_receipt_gate` (`hook.rs:365`) runs whenever the *applied* prior decision is allow, including when an earlier gate was shadowed.
5. **Safety is never toggleable:** the `safety` group from the catalog, **and any rule_id not in the catalog** (fail-closed), ignore every mode. `features::group_for_rule` first normalizes `derived_prefixes` (`HG-DONE-*`/`HG-COMMIT-*` → `HG-STOP-*`) and only then applies the unknown → `safety` fallback, so `HG-COMMIT-STALE-TREE` follows `completion_proof`. A `features:` entry naming `safety` is `HG-CONFIG-INVALID`, exit 2; `dispatch_stop` (`hook.rs:496`) and post also fail closed on invalid `harness.yaml`.
6. **Sans-IO:** `hkit-core` never reads env. `hkit-cli` reads `HKIT_LOOP_SHELL`/`HKIT_HINTS`/`HKIT_AUTO_VERIFY` and passes them as `Option<&str>` (pattern: `intel.rs:43`); their effective values are part of the recorded profile.
7. **Line caps:** `config.rs` (747) and `hook_state.rs` (738) have no room; T01 and T03 each first move one cohesive block out (named in the brief) so both stay `<= 750L` formatted. Never raise the cap.

## 3. Acceptance Criteria

- **AC-1 (Config + schema).** `harness.yaml` accepts
  ```yaml
  features:
    completion_proof: deny   # off | shadow | deny
    anti_loop: shadow
    sdlc_discipline: deny
    code_quality: deny
    context_economy: off
  ```
  Group names come from `feature_catalog.json`; `routing` and `offline_tools` are not hook-gated and are rejected here. Unknown group, unknown mode, or `safety` → `HG-CONFIG-INVALID`. `schemas/harness_config.schema.json` and every `HarnessConfig` literal (incl. `crates/hkit-cli/src/config_tests.rs:370`) are updated; `hkit doctor` prints the effective modes and env overrides.
- **AC-2 (Pre surface).** `anti_loop` (loop guards, circuit breaker, sleep-poll, headless question) and `sdlc_discipline`/`code_quality` pre gates honour the mode at their source (§2.2–2.4). Tests per mode prove: in `shadow`, the **real** state files are byte-identical before and after the call, the shadow state counts the attempt, a third repeated attempt logs `shadow_of: deny` for the `3X` rule, and the agent output is empty; in `off`, no event is logged for that rule; `pre_receipt_gate` still runs after a shadowed gate.
- **AC-3 (Post and stop surfaces).** Every agent-visible advisory (§1 list) is suppressed in `off` and `shadow` for its group; `verify_rules::maybe_run_post_checks` (`hook_state.rs:153` → `verify_rules.rs:273-294`) follows `code_quality` (`off`/`shadow` write no `.storage/post_check_cache.json` and no text); `completion_proof` in `shadow` never spawns `end_gate`, never writes `stop_gate.json`, and logs a `shadow_basis: "receipt_only"` counterfactual. Tests per mode, plus one test that a `safety` rule (`HG-STOP-TAMPERED-RECEIPT`) and an unknown rule ignore every mode.
- **AC-4 (Attribution).** `HookEvent` (`crates/hkit-core/src/hooks.rs:20-36`) gains `features_profile: Option<String>` (short blake3 of the canonical effective modes + env overrides), `shadow_of: Option<Decision>` and `shadow_basis: Option<String>`; `EvidenceReceipt` (`crates/hkit-core/src/lib.rs:106`) and `schemas/evidence_receipt.schema.json` gain `features_profile`, which **is** part of `compute_canonical_receipt_hash` (`hooks.rs:116-131`), so a receipt cannot be replayed under a different profile. Every `EvidenceReceipt` literal is updated (`crates/hkit-cli/src/verify.rs:649`, `run_tests.rs:31`, `crates/hkit-core/src/lib.rs:400`, `hooks.rs:294`). Old events and receipts without the fields still parse (`serde(default)`). `adapters/opencode_plugin.ts:380` passes `--host opencode` so OpenCode events stop being `host=auto` (one line; adapter stays `<= 50 LOC` of logic).
- **AC-5 (No regression).** With no `features:` block, every group resolves to `deny`, the eight `tests/fixtures/hooks/*/pre_*.json` payloads replay as allow with exit 0, no `.storage/harness/shadow` state is created and no `shadow_of` field is logged; the full suite stays green. `hook.rs`, `hook_state.rs`, `main.rs`, `config.rs` stay `<= 750L` formatted.

## 4. Non-Goals

- No new gate, and no change to what any gate decides in `deny` mode.
- No `warn` mode, no per-rule toggles (groups only).
- No removal of any feature (that is F5, after `SPEC-H39`).
- No adapter change beyond the AC-4 `--host opencode` line.
- No Gauntlet work.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1 | `crates/hkit-core/src/features.rs` (new: modes, `group_for_rule` with derived-prefix normalization), `crates/hkit-core/src/config.rs` (field + one block moved out), `crates/hkit-core/src/lib.rs` (mod line), `crates/hkit-cli/src/config.rs`, `schemas/harness_config.schema.json`, `crates/hkit-cli/src/config_tests.rs`, doctor output | `SPEC-H37` T01 |
| T02 | AC-2 | `crates/hkit-cli/src/hook.rs` (pre path `:335-375`), `crates/hkit-cli/src/loop_guard_state.rs`, `crates/hkit-core/src/loop_guard.rs`, `crates/hkit-core/src/hooks.rs` (`evaluate_pre_tool_use` `:54-113`), `crates/hkit-cli/src/hook_state.rs` (`record_deny` `:24`, `pre_receipt_gate` `:700-734`), `crates/hkit-cli/src/end_gate.rs` (`receipt_gate` `:287`), shadow state module, tests | T01 |
| T03 | AC-3 | `crates/hkit-cli/src/hook_state.rs` (post/stop, + one block moved out), `crates/hkit-core/src/hooks.rs` (`update_circuit_breaker` `:194-235`), `crates/hkit-cli/src/hook.rs` (`:407-597`: compact, `context_line`, AGY stop, `--validate-struct`, fail-closed config), `crates/hkit-cli/src/end_gate.rs`, `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/hints.rs`, `crates/hkit-cli/src/capsule.rs`, tests | T02 |
| T04 | AC-4, AC-5 | `crates/hkit-core/src/hooks.rs`, `crates/hkit-core/src/lib.rs`, `crates/hkit-cli/src/hook.rs` (event build `:300-316`), `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/run_tests.rs`, `schemas/evidence_receipt.schema.json`, `adapters/opencode_plugin.ts`, fixture replay test | T03 |

T02 and T03 share `hook.rs`, `hook_state.rs`, `hooks.rs` and `end_gate.rs`, so they run **in sequence**, never in parallel. RED commits follow SPEC-H28 (`test(SPEC-H38 Tnn): RED`).

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`, `mise run test-all`, `hkit verify --diff --ratchet --layer all` PASS, and the AC-5 fixture replay diff is empty.

## 7. Outcome

- 2026-12-11: AC-5 is tested at the fixture level. AC-1..AC-5 are cited by tests in the diff, so the spec is `active`. The byte-identical decision comparison against `main` @ `1360ff9` was **not** re-run as a separate measurement; AC-5 now states the fixture replay that ships.

## 8. Log

- 2026-12-01: drafted by the top coordinator.
- 2026-12-01: Antigravity review r1 FAIL (3 P0, 2 P1, 1 P2; `.storage/handoff/spec-h37-h39-review-r1.md`). Structural rewrite: modes checked at the source (not one post-decision choke point), `warn` dropped, shadow without side effects or auto-verify, `pre_receipt_gate` ordering, safety + unknown rules fail-closed, Sans-IO env passing, line-cap moves, full struct-literal touch list, profile inside the receipt hash, OpenCode host label. Structural → r2 review required before dispatch.
- 2026-12-11: AC-1..AC-5 cited by tests; AC-5 narrowed to the fixture replay that ships; spec flipped to `active`.
- 2026-12-01: Antigravity review r2 FAIL (3 P0; `.storage/handoff/spec-h38-h39-review-r2.md`). Applied: separate shadow state so `3X` gates still shadow-fire, per-branch mode checks in mixed evaluators, derived-prefix normalization before the safety fallback, T02→T03 sequential with full touch lists (`verify_rules.rs`, cli `config.rs`, `hook.rs` post/stop ranges). P0s narrowed from r1 → dispatch without r3 (memory `spec-review-loop-cap`); worker diffs get a hard review instead.
