---
type: Spec
id: SPEC-H37
title: Feature Catalog and Passive Usage Signal
description: "Inventory every hkit feature by the job it does, map each HG rule_id to one feature group in a single machine-readable catalog, and mine existing hook telemetry (cleaned of test contamination) to measure how often each gate fires and how often it is right — before any toggle or A/B run."
rag_index: false
tags: [spec, features, catalog, telemetry, subtraction, measurement]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H38-feature-toggles-shadow-mode.md
  - docs/specs/SPEC-H39-feature-baseline-and-ablation.md
  - docs/specs/SPEC-H15-dogfood-telemetry-and-commit-flow.md
  - crates/hkit-core/src/hooks.rs
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H37 — Feature Catalog and Passive Usage Signal

> **Program:** feature-value study, phase F0+F1 (this spec) → F2 toggles (`SPEC-H38`) → F3/F4 baseline and ablation (`SPEC-H39`) → F5 keep/warn/remove decision → Gauntlet alignment (out of scope). **Baseline:** `main` @ `1360ff9`.

## 1. Context and Evidence

hkit grew one spec at a time (H05–H36). Nobody can say today which features earn their cost. The only A/B so far was all-or-nothing (harness vs noharness, n=3, 2026-11-30): total tokens S −22%, M +15%, C +19%, Z −41%. That cannot attribute value to any single gate.

The telemetry already on disk gives a free first signal. `.storage/harness/hook_events.jsonl` (22,463 events, 2026-11-22..12-01, one repo) shows:

| rule_id | deny | note |
|---|---:|---|
| `HG-NO-VERIFY-BYPASS` | 182 | **181 are `host=auto` on 2026-11-23..26 with `payload_preview == null`, and stop at the SPEC-H15 fix `83d5a9d` (2026-11-26T23:12:29Z).** Culprit: `data-ml/tests/test_medallion.py::test_evidence_receipt_contract_and_live_hkit_hooks` ran `hkit hook pre --tool Bash --cmd "git commit -n -m x"` with no `--repo`/`--host` (moved to `data-ml/tests/test_contracts.py:423-464` by the fix). The 1 `host=claude` null-preview event at 2026-11-26T00:53:08Z is test-generated too. |
| `HG-STOP-STALE-TREE` + `HG-COMMIT-STALE-TREE` | 56 | frequent friction |
| `HG-BRONZE-READONLY` | 37 | safety invariant |
| `HG-STOP-VERDICT-FAIL` | 32 | likely the highest-value gate |
| `HG-LOOP-READ-3X`, `HG-CIRCUIT-BREAKER-3X` | 7, 6 | rare |
| Design Gate, RED, AC, frozen test, scope, write-loop, most ratchets | 0 | never denied here |

Two lessons: (1) raw counts are contaminated, so the signal must be cleaned before anyone reads it; (2) a large part of the gate surface may never fire.

**`host=auto` is not "test":** `adapters/opencode_plugin.ts:380` calls hkit without `--host`, so **every real OpenCode event is `host=auto`** (4,105 such events before `83d5a9d`, including real `HG-STOP-STALE-TREE`/`HG-NO-SLEEP-POLL` denies). A host-based filter would delete the OpenCode signal. Labelling OpenCode events properly is a one-line adapter fix that belongs to `SPEC-H38` T04, not here.

## 2. Acceptance Criteria

- **AC-1 (Single feature catalog).** One machine-readable file `crates/hkit-core/src/feature_catalog.json`, the only source of truth that `SPEC-H38` (Rust, via `include_str!`) and this spec's miner (Python) both read. Each entry: `id`, `group`, `job` (one sentence: the pain it prevents), `rule_ids` (every `HG-*` it can emit), `surface` (`pre|post|stop|commit|verify|offline`), `code` (`file:line` anchors), `current_toggle` (how it is switched today, or `none`), `metric` (how its value is measured). Groups are fixed: `safety`, `completion_proof`, `anti_loop`, `sdlc_discipline`, `code_quality`, `context_economy`, `routing`, `offline_tools`. A schema `schemas/feature_catalog.schema.json` (Draft 2020-12) validates it.
- **AC-2 (Completeness is tested, not trusted).** A test fails if any `"HG-..."` string literal emitted by non-test code under `crates/*/src/` is missing from the catalog, or if the catalog names a rule_id that no code emits. "Non-test" excludes `*_tests.rs` files **and** inline `#[cfg(test)] mod` blocks. Rule IDs synthesized at runtime are declared, not guessed: `end_gate.rs:293,301` derive `HG-DONE-*` and `HG-COMMIT-*` from `HG-STOP-*` via `replacen`, so the catalog has `"derived_prefixes": {"HG-DONE": "HG-STOP", "HG-COMMIT": "HG-STOP"}` and the test expands every `HG-STOP-*` through them (this is how `HG-COMMIT-STALE-TREE`, 12 real denies, gets mapped). `OK`/informational codes (`HG-PRE-OK`, `HG-STOP-OK`, `HG-POST-RESET`, `HG-*-OK`, `HG-*-NO-HARNESS`) are listed under an explicit `informational` array, not dropped silently. `safety` entries carry `"toggleable": false`; the `safety` group contains at least `HG-BRONZE-READONLY`, `HG-SECRET-ARGV`, `HG-LAYER-*-LEAK`, `HG-CONFIG-INVALID`, `HG-HOOK-CORRUPT-STATE`, `HG-STOP-TAMPERED-RECEIPT`, `HG-STOP-INVALID-STRUCT`, `HG-STOP-DOCS-CONFIG`, `HG-PACK-INVALID`, `HG-NO-VERIFY-BYPASS`, `HG-WORKTREE-RM-LITERAL`.
- **AC-3 (Clean usage miner).** `data-ml/src/hkit_data/feature_usage.py` + console script `hkit-feature-usage` (`<= 400L`, stdlib + existing deps). Inputs: one or more `hook_events.jsonl` paths (the repo's own, the archived worktree copies under `.storage/archive/*/**/hook_events.jsonl`, and any other repo root the owner passes with `--events`). It is **read-only** on every input. Output: `.storage/feature_usage/usage.json` + `usage.md` with, per feature and per rule_id: allow/deny/warn counts, distinct `trace_id`s, hosts, first/last seen, and a `never_fired` list from the catalog. **Contamination filter:** events judged test-generated are excluded and counted separately (`excluded_test_events`, broken down by rule), matching **signatures, never whole hosts**: (a) `HG-NO-VERIFY-BYPASS` with `payload_preview == null` before `83d5a9d` (2026-11-26T23:12:29Z), plus the `HG-PRE-OK`/`HG-POST-RESET` the same test invocation logged within 1 s before it; (b) events whose `repo_root` is a temp dir with no matching worker trace. Real OpenCode `host=auto` events must survive the filter (boundary test with one real `HG-STOP-STALE-TREE` `host=auto` event). **Reproducibility:** `--before <utc>` pins the snapshot (the live file keeps growing); events with `trace_id == null` (all before ~2026-11-25) are grouped by `(host, repo_root, date)` instead.
- **AC-4 (Precision sample and report).** For the top 5 deny rule_ids after cleaning, sample up to 20 deny events each (all if fewer), and classify each as `true_positive` (blocked something that was wrong), `false_positive` (blocked correct work), or `unclear`, with a one-line reason drawn from `reason`, `payload_preview`, and the session export when available (`opencode --standalone` exports only, collected after workers finish). Report in `docs/reports/2026-12-0x-feature-usage-signal.md`: the cleaned table, the precision table, the never-fired list, and a **candidate list** per feature: `keep` / `measure in H39` / `remove candidate`. No feature is removed by this spec.

## 3. Non-Goals

- No toggles, no hook behaviour change, no Rust change except adding the JSON file and the AC-2 test (`SPEC-H38` owns behaviour).
- No new agent runs (that is `SPEC-H39`).
- No edits to any Bronze source; `hook_events.jsonl` files are read, never rewritten or truncated.
- No Gauntlet work.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-core/src/feature_catalog.json`, `schemas/feature_catalog.schema.json`, one test file in `crates/hkit-core/src/` (new, `<= 150L`) | — |
| T02 | AC-3 | `data-ml/src/hkit_data/feature_usage.py`, `data-ml/tests/test_feature_usage.py`, `data-ml/pyproject.toml` (script entry) | T01 |
| T03 | AC-4 | `docs/reports/2026-12-0x-feature-usage-signal.md`, `.storage/feature_usage/*` | T02 |

T03 is analysis, not code: its output is judged by Antigravity (cross-model) before the coordinator accepts it.

## 5. Verification (fail-closed)

`cargo test -q` (AC-2 completeness test), `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q`, `hkit verify --diff --repo .` PASS. T03: the report's cleaned counts must be reproducible by running `hkit-feature-usage` on the same inputs (the report states the exact command).

## 6. Log

- 2026-12-01: drafted by the top coordinator from a read-only mining pass over `.storage/harness/hook_events.jsonl`.
- 2026-12-01: Antigravity review r1 FAIL (2 P0, 1 P1, 1 P2; `.storage/handoff/spec-h37-h39-review-r1.md`). Applied: signature-only contamination filter (OpenCode is `host=auto`), derived `HG-DONE-*`/`HG-COMMIT-*` prefixes and `#[cfg(test)]` exclusion, corrected dates and culprit, `--before` snapshot and null-trace fallback, explicit safety list. Narrow P0s → no r2 for this spec (memory `spec-review-loop-cap`).
