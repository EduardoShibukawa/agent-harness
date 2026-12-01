---
type: Spec
id: SPEC-H38
title: Feature Toggles with Shadow Mode and Attribution
description: "One `features:` block in harness.yaml sets each non-safety feature group to off|shadow|warn|deny (default = today's behaviour), applied at a single choke point before every hook decision is emitted; every hook event and receipt records the active profile hash so A/B runs can attribute outcomes to features."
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
  - schemas/harness_config.schema.json
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H38 — Feature Toggles with Shadow Mode and Attribution

> **Program:** phase F2 of the feature-value study (see `SPEC-H37` §header). **Depends on:** `SPEC-H37` T01 (`crates/hkit-core/src/feature_catalog.json` maps each `rule_id` to a group). **Baseline:** `main` @ `1360ff9`.

## 1. Context

Today only a few features can be switched, each in its own way: `context_budget`/`context_map` in `harness.yaml`; `HKIT_HINTS` (`crates/hkit-core/src/intel.rs:43`), `HKIT_LOOP_SHELL` (`crates/hkit-cli/src/loop_guard_state.rs:107`, `off|warn|deny`), `HKIT_AUTO_VERIFY` (`crates/hkit-cli/src/end_gate.rs:267`) as env vars. Every other gate is always on. Env toggles are per process and are **not recorded** in `hook_events.jsonl` or receipts, so an A/B run cannot tell which configuration a session ran under.

The pre-hook already funnels every decision through one value before it is recorded (`crates/hkit-cli/src/hook.rs:346-375`, then `append_hook_event` at `hook.rs:316`); stop and post emit through `hook_state.rs:583` (`emit_decision`) and `hook_state.rs:671` (`emit_stop`). That is where a mode can be applied once, instead of inside each gate.

## 2. Design Gate

1. **Edit:** add `features: Option<FeatureModes>` to `HarnessConfig` (`config.rs` is `747/750L`: the field only, ≤ 2 lines); all parsing, validation and the apply logic live in a **new** `crates/hkit-core/src/features.rs` (`<= 300L`).
2. **Deepest module:** one pure function `features::apply(modes, &HookDecision) -> Applied { decision, shadow_of: Option<Decision>, warned: bool }`. Callers do not branch per gate.
3. **Modes:** `deny` (today), `warn` (allow, and the agent sees the reason as advice), `shadow` (allow, the agent sees **nothing**, the event records what would have happened), `off` (allow, no event for that rule). Default when the block or a group is absent: `deny` — zero behaviour change.
4. **Safety is not toggleable:** a `features:` entry for `safety` (Bronze, secret/PII, invalid config) makes the config invalid → `HG-CONFIG-INVALID`, exit 2 (fail-closed, AGENTS.md invariants 1, 2, 5).
5. **Env toggles fold in, not duplicated:** `HKIT_LOOP_SHELL` and `HKIT_HINTS` keep working as overrides, and their effective value is part of the recorded profile.

## 3. Acceptance Criteria

- **AC-1 (Config + schema).** `harness.yaml` accepts:
  ```yaml
  features:
    completion_proof: deny   # off | shadow | warn | deny
    anti_loop: shadow
    sdlc_discipline: warn
    code_quality: deny
    context_economy: deny
  ```
  Group names come from `feature_catalog.json` (`SPEC-H37` AC-1); `routing` and `offline_tools` are not hook-gated and are rejected here. Unknown group, unknown mode, or `safety` → `HG-CONFIG-INVALID`. `schemas/harness_config.schema.json` is updated, and `hkit doctor` prints the effective modes.
- **AC-2 (Single choke point).** Every hook decision with `Decision::Deny` goes through `features::apply` before it is emitted, recorded, or counted. In `shadow` and `off`, `hook_state::record_deny` (circuit-breaker input, `hook.rs:349-372`) is **not** called, so a shadowed gate cannot trip a real circuit breaker. Tests: per mode × at least one rule from each toggleable group, pre and stop surfaces, plus a test that a `safety` rule ignores every mode.
- **AC-3 (Attribution).** `HookEvent` (`crates/hkit-core/src/hooks.rs:20-36`) gains `features_profile: Option<String>` (short blake3 of the canonical effective modes, env overrides included) and `shadow_of: Option<Decision>`; `EvidenceReceipt` (`crates/hkit-core/src/lib.rs:106`) and `schemas/evidence_receipt.schema.json` gain `features_profile`. Old events without the fields still parse (`serde(default)`), and the receipt hash stays deterministic for a fixed profile.
- **AC-4 (No regression).** With no `features:` block, the full test suite and a replay of the fixtures in `tests/fixtures/hooks/` produce byte-identical decisions and exit codes to `main` @ `1360ff9`. `hook.rs`, `hook_state.rs`, `main.rs` stay `<= 750L` formatted (they are at 729/738/749 today: move code out if needed, never raise the cap).

## 4. Non-Goals

- No new gate, and no change to what any gate decides — only how its decision is applied.
- No per-rule toggles (groups only; per-rule is a later spec if H39 shows a need).
- No removal of any feature (that is the F5 decision after `SPEC-H39`).
- No change to `adapters/*` beyond what AC-3 needs (if any; they stay `<= 50 LOC`).
- No Gauntlet work.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1 | `crates/hkit-core/src/features.rs` (new), `crates/hkit-core/src/config.rs` (field only), `crates/hkit-core/src/lib.rs` (mod line), `schemas/harness_config.schema.json`, doctor output line | `SPEC-H37` T01 |
| T02 | AC-2 | `crates/hkit-core/src/features.rs`, `crates/hkit-cli/src/hook.rs`, `crates/hkit-cli/src/hook_state.rs`, tests | T01 |
| T03 | AC-3, AC-4 | `crates/hkit-core/src/hooks.rs`, `crates/hkit-core/src/lib.rs`, `schemas/evidence_receipt.schema.json`, `crates/hkit-cli/src/hook.rs` (event build `:300-316`), tests | T02 |

RED commits follow SPEC-H28 (`test(SPEC-H38 Tnn): RED`).

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`, `mise run test-all`, `hkit verify --diff --ratchet --layer all` PASS, and the AC-4 fixture replay diff is empty.

## 7. Log

- 2026-12-01: drafted by the top coordinator.
