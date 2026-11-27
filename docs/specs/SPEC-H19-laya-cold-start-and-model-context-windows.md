---
type: Spec
id: SPEC-H19
title: Laya Cold Start Stays Free and Context Budget per Model Window
description: "With fewer than 200 calibration samples Laya no longer escalates a worker pool to the paid frontier_reasoner by itself: it scores risk with the default weights and escalates only on risk or a critical path. The context-budget advisory fires at a fraction of the reporting model's own context window (a harness.yaml windows table, matched by the model the host reports), and this repo warns at 50% and 80%."
rag_index: false
tags: [spec, routing, laya, curate, context-budget, hooks]
related:
  - docs/specs/SPEC-H16-context-budget-on-all-hosts.md
  - docs/specs/SPEC-H18-alti-dogfood-findings.md
  - crates/hkit-core/src/route.rs
  - crates/hkit-core/src/context_budget.rs
  - crates/hkit-core/src/hook_payload.rs
  - crates/hkit-cli/src/loop_guard_state.rs
  - adapters/opencode_plugin.ts
  - schemas/harness_config.schema.json
updated: 2026-11-27T06:00:00Z
horizon: V1
adrs: []
status: draft
acs:
  AC-1: "`evaluate_laya_escalation` and `evaluate_laya_escalation_basic` with `sample_size < 200` report `fallback_triggered: true` but do not escalate because of it: they score risk with `LayaWeights::default()` bps and threshold (900), so `bulk_coder` with 0 errors, 0 thrash, 0 denies, 0 rework and no critical path stays `bulk_coder` (`escalated: false`); 2 errors (900 bps) escalates to `frontier_reasoner`; a critical path escalates; loaded weights with `escalate_threshold_bps: 10000` and `sample_size: 50` still escalate at 2 errors (the defaults win); with `sample_size >= 200` the loaded weights are used and behaviour is unchanged."
  AC-2: "`context_budget.windows` (optional map, model key -> integer tokens) is accepted by `hkit-core` config parsing and by `schemas/harness_config.schema.json`: up to 64 entries, keys 1..=128 characters, values 1000..=10000000; an empty key, a 129-character key, a value of 999 or 10000001, or 65 entries are rejected by both; omitted = empty map and today's behaviour."
  AC-3: "`latest_context_usage(tail)` returns the tokens of the last qualifying line (same rules as today's `latest_context_tokens`, which now returns `latest_context_usage(tail).map(|u| u.tokens)`) plus its model: a Claude assistant line's `message.model`, an Antigravity `PLANNER_RESPONSE` line's `model`, `None` when absent. `window_for(budget, model)` picks, case-insensitively, the exact key, else the longest key that is a prefix of the model or of the model's text after its last `/`, else `budget.tokens`. `advise_model(budget, used, model, warned)` levels against that window; its text is `[hkit] context-budget: ~{used} tokens in context ({pct}% of {window} for {key}). Write .storage/handoff/HANDOFF.md and continue in a new session.` when a key matched, and exactly today's `advise` text otherwise; `advise(budget, used, warned)` equals `advise_model(budget, used, None, warned)`."
  AC-4: "A hook payload's `context_model` (non-empty string, at most 256 characters) is normalized into `NormalizedHookPayload.context_model`; `context_line` uses the transcript's model when the transcript gives a count, else `context_model`, and calls `advise_model`. With `context_budget: {tokens: 300000, warn_at: [0.5], windows: {deepseek-v4.1-flash: 100000}}`, a Standard PostToolUse payload with `context_tokens: 60000` and `context_model: cent-ai/deepseek-v4.1-flash-free` gets the advisory naming `100000` once; the same payload with no `context_model` gets none (60000 < 150000). The OpenCode plugin sends `context_model` as `<providerID>/<modelID>` (or `modelID` alone when `providerID` is missing) of the session's last assistant `message.updated`, next to `context_tokens`."
---

# SPEC-H19 — Laya Cold Start Stays Free and Context Budget per Model Window

> **Baseline:** `EduardoShibukawa/spec-h18` @ `5b0b142` (PR #15, stacked on #14; neither merged yet; this branch stacks on both because SPEC-H18 changed `config.rs`). **Horizon:** V1. **Review (Gemini):** pending. **Source:** owner answers after SPEC-H18 (2026-11-27): alti `max_suppressions` is not declared (no alti change); "sim" to a spec for the curate cold-start advice; context budget "por porcentagem ... 50%", chosen as 50% of each model's own window.

## 1. Problem

1. **Cold start recommends the paid pool.** `crates/hkit-core/src/route.rs:158` sets `fallback_triggered = weights.sample_size < 200` and puts it straight into `should_escalate`. With no Gold `laya_weights.json` (any fresh repo, e.g. alti), `sample_size` is 0, so `bulk_coder` always escalates to `frontier_reasoner`, the paid pool. `hkit curate` prints that as `laya_calibration.recommended_pool` while its own top-level `recommended_pool` (`evaluate_escalation_policy`) says `bulk_coder`; `hkit route --laya-escalate` without cloud keys picks it for real. The owner's rule is free pools first and paid workers only with approval, so "not enough data" must not mean "pay".
2. **One window for every model.** `context_budget.tokens` (300000 here) is the same for the coordinator, the Gemini reviewers and the free OpenCode workers, whose windows differ. The owner wants the advisory at a percentage of the model's own window. `advise` has no model input, although all three hosts report one: Claude `message.model`, Antigravity `PLANNER_RESPONSE.model` (`gemini-4-hydrogen-high` in the r1 review transcript), OpenCode `info.modelID`/`providerID` in the plugin (not sent to the hook today).

## 2. Target Behavior

### 2.1 Laya cold start (AC-1, `crates/hkit-core/src/route.rs`)

- In `evaluate_laya_escalation_inner`: `let uncalibrated = weights.sample_size < 200;` `let w = if uncalibrated { LayaWeights::default() } else { weights.clone() };` (or copy the five bps fields). `risk_score_bps` and `escalate_threshold_bps` come from `w`; `should_escalate = risk_score_bps >= w.escalate_threshold_bps || touches_critical`; `fallback_triggered = uncalibrated` (the field keeps its name and now means "default weights in use"). The terminal-pool and Dream-pool arms do not change.
- Doc comments on `evaluate_laya_escalation` and `evaluate_laya_escalation_inner` say "escalate-only on risk or criticality; fewer than 200 samples uses the default weights".
- `evaluate_laya_escalation_with_quota`, `curate.rs`, `hkit-cli/src/route.rs` do not change; their output changes only through the core.

### 2.2 Per-model windows (AC-2, AC-3, `crates/hkit-core/src/context_budget.rs`)

- `ContextBudget` gains `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")] pub windows: BTreeMap<String, u64>`; `deny_unknown_fields` stays. `validate` adds: `windows.len() <= 64`; each key `1..=128` chars (`chars().count()`); each value `1000..=10_000_000`.
- `pub struct ContextUsage { pub tokens: u64, pub model: Option<String> }` and `pub fn latest_context_usage(tail: &str) -> Option<ContextUsage>`: the body of today's `latest_context_tokens`, also capturing `model` (agy: `value["model"]`; Claude: `message["model"]`; non-string or empty -> `None`). `latest_context_tokens` becomes a one-line wrapper, so its existing tests stay as they are.
- `pub fn window_for<'a>(budget: &'a ContextBudget, model: Option<&str>) -> (u64, Option<&'a str>)`: lowercase the model and every key; an exact match wins, else the longest key that is a prefix of the full model or of the text after its last `/`; no model or no match -> `(budget.tokens, None)`.
- `pub fn advise_model(budget, used, model: Option<&str>, warned) -> Option<(u8, String)>`: today's `advise` logic against `window_for(...).0`; text per AC-3. `advise` keeps its signature and calls `advise_model(budget, used, None, warned)`.
- `schemas/harness_config.schema.json` `context_budget.properties.windows`: `{"type": "object", "maxProperties": 64, "propertyNames": {"minLength": 1, "maxLength": 128}, "additionalProperties": {"type": "integer", "minimum": 1000, "maximum": 10000000}}`.

### 2.3 Model in the hook path (AC-4)

- `crates/hkit-core/src/hook_payload.rs`: `NormalizedHookPayload.context_model: Option<String>` from `value["context_model"]`, a string of 1..=256 chars (anything else -> `None`), next to `context_tokens`.
- `crates/hkit-cli/src/loop_guard_state.rs` `context_line`: `transcript_tokens` returns `Option<ContextUsage>` (via `latest_context_usage`); `let (used, model) = transcript usage .map(|u| (u.tokens, u.model)).or(norm.context_tokens.map(|t| (t, norm.context_model.clone())))?;` both slots call `advise_model(&budget, used, model.as_deref(), state.context_*)`.
- `adapters/opencode_plugin.ts`: keep a `lastModelBySess` map next to `lastInBySess`, set in the `message.updated` handler when `info.role === "assistant"` and `info.modelID` is a non-empty string (`${providerID}/${modelID}` when `providerID` is a non-empty string); the post-hook payload adds `context_model: lastModelBySess.get(key)` only when set. The adapter's existing `context_tokens` test gains the `context_model` assertions.

### 2.4 This repo's `harness.yaml` (T04)

- `context_budget.warn_at: [0.5, 0.8]`; `tokens: 300000` stays the fallback. `windows` gets one entry per model in use (Claude coordinator, the Gemini reviewer, the free worker models) only when its window comes from the provider's documentation, cited in the commit message; an undocumented model gets no entry and uses the fallback.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/route.rs` (2.1; add `#[cfg(test)] #[path = "route_laya_tests.rs"] mod route_laya_tests;` at the end), `crates/hkit-core/src/route_laya_tests.rs` (new: one table test preceded by `// SPEC-H19:AC-1` covering every case in AC-1 for both `evaluate_laya_escalation` and `evaluate_laya_escalation_basic`, plus `evaluate_laya_escalation_with_quota` on a cold `bulk_coder` with 2 errors and a free cloud model -> held at `bulk_coder`, `mode: free_cloud_preferred`). Existing `route.rs` tests that relied on cold-start escalation may be updated only to set `sample_size: 200` or to assert the AC-1 result; list each one in the report | AC-1 | — | `cargo fmt --all -- --check && cargo test -p hkit-core route && cargo test -p hkit-cli && cargo clippy --workspace --all-targets -- -D warnings`; formatted `route.rs` <= 750 |
| **T02** | `crates/hkit-core/src/context_budget.rs` (2.2), `crates/hkit-core/src/context_budget_tests.rs` (tests preceded by `// SPEC-H19:AC-2`: `parse_harness_config` with a `windows` map accepts the bounds and rejects every AC-2 case, omitted = empty; and `// SPEC-H19:AC-3`: `latest_context_usage` on a Claude line, an agy line, a line without a model; `window_for` exact, prefix, after-`/` prefix, longest-prefix wins, case-insensitive, no match; `advise_model` text with and without a match; `advise` == `advise_model(.., None, ..)`; the two existing `ContextBudget { .. }` literals gain `windows: Default::default()`), `crates/hkit-core/src/hook_payload.rs` (2.3 `context_model`), `schemas/harness_config.schema.json` (2.2), `data-ml/tests/test_contracts.py` (one test preceded by `# SPEC-H19:AC-2`: the AC-2 accept and reject cases against the schema) | AC-2, AC-3 | — | `cargo fmt --all -- --check && cargo test -p hkit-core context_budget && cargo test -p hkit-core hook_payload && cargo test -p hkit-core config && cargo clippy --workspace --all-targets -- -D warnings && cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q tests/test_contracts.py` |
| **T03** | `crates/hkit-cli/src/loop_guard_state.rs` (2.3 `context_line`), `crates/hkit-cli/src/hook_state_tests.rs` (one test `context_budget_model_window`, preceded by `// SPEC-H19:AC-4`: the AC-4 temp-repo cases; plus a Claude transcript whose `message.model` matches a `windows` key wins over a different `context_model`), `adapters/opencode_plugin.ts` (2.3), `adapters/opencode_plugin.test.ts` (extend the `context_tokens` test: `context_model` is `cent-ai/deepseek-v4.1-flash-free` after a `message.updated` with both ids, `deepseek-v4.1-flash-free` without `providerID`, absent before any assistant message) | AC-4 | T02 | `cargo fmt --all -- --check && cargo test -p hkit-cli context_budget && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && mise run test-adapters` |
| **T04** | Coordinator: `harness.yaml` (2.4), `docs/tasks/SPEC-H19/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`, `hkit install-user` (adapter change); section 5 | — | T01, T02, T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: core `route.rs` 662, `context_budget.rs` 109, `context_budget_tests.rs` 195, `hook_payload.rs` 679, `loop_guard_state.rs` 488, `hook_state_tests.rs` 698, `adapters/opencode_plugin.ts` 550; every file stays <= 750 formatted. T01 shares no file with T02/T03; T03 builds on T02's API.

## 4. Non-Goals

- No alti change (owner: alti's `max_suppressions` stays undeclared).
- No change to `evaluate_escalation_policy`, to `with_quota`'s free-cloud hold, to how Gold computes `laya_weights.json`, or to the 200-sample threshold.
- No automatic window discovery (no provider API calls, no models.dev cache); windows are declared in `harness.yaml`.
- No change to the advisory's delivery per host (SPEC-H16) or to `context_warned`/`context_shown` storage; a model switch mid-session keeps the stored level.

## 5. Verification (T04)

With the reinstalled `hkit`: (1) in a scratch repo with no Gold, `hkit curate --repo <scratch>` gives `laya_calibration.recommended_pool: bulk_coder`, `fallback_triggered: true`; this repo's `curate` output is unchanged (calibrated weights); (2) in a temp repo with the AC-4 `context_budget`, a Standard PostToolUse payload (`context_tokens: 60000`, `context_model: cent-ai/deepseek-v4.1-flash-free`) prints the advisory naming the window once, and a Claude PostToolUse payload whose transcript copy has `message.model` matching a key prints it with that key; (3) after `hkit install-user`, the installed OpenCode plugin sends `context_model` (adapter test); (4) `hkit doctor --repo .` `ok` with the new `harness.yaml`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 | `cent-ai/deepseek-v4.1-flash-free` |
| 2 | T03 | `cent-ai/deepseek-v4.1-flash-free` |
| 3 | T04 (coordinator) | — |
