---
type: Spec
id: SPEC-H51
title: Port the LiveBench v3 Local Fixes Onto the Branch
description: "Three hkit fixes measured in LiveBench v3 lived only as uncommitted edits in the main checkout; every install from this branch erased them. Port the stackless verify_rules pass and the PostToolUse code-quality hint; put the Bronze relaxation through adversarial review first, because SPEC-H46 rejected the same exemptions twice."
rag_index: false
tags: [spec, verify, code-quality, bronze, livebench]
related:
  - docs/specs/SPEC-H45-livebench-r2-and-line-budget-scope.md
  - docs/specs/SPEC-H46-bronze-cause-hints.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3]
---

# SPEC-H51 — Port the LiveBench v3 Local Fixes

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` after SPEC-H50. **Source:** the uncommitted diff in `/Users/shibuka/orca/agent-harness` (branch `spec-h42-bronze-os`), saved as `.storage/handoff/livebench-local-fixes.patch` (6 files, +345/−45). **Owner decision (2026-12-08):** port through this spec; hold `mise run install` until it merges.

## 1. Context — evidence

1. **LiveBench v3** (`llm-homelab/bench/livebench/runs_hkit_toggles_v3/REPORT_POST_FIX.md`) ran a build carrying three local fixes: 35/48 passes vs 30/48 in v2, 0 aborts. At 13:48 the coordinator's `mise run install` (`d2422e2`) overwrote `~/.local/bin/hkit` with a build lacking them. Arms 08..12 then ran on the regressed binary.
2. **Stackless `verify_rules` (fix A).** With no language stack, `execute_rules` commands that exit 0 without an `X passed` line (`py_compile`, `node --check`) count 0 tests, and `HG-STOP-NO-RECEIPT` fires (21 denies in v2, 0 in v3). Patch: `verify.rs:613-627` counts each passing command when stacks are empty and nothing was counted; a failing command with 0/0 counts one failure.
3. **PostToolUse code quality (fix B).** `maybe_check_code_quality` (debounced on a blake3 hash in `.storage/cq_check_cache.json`) flags function length > 45, nesting > 4, suppressions over budget and intra-file duplicated 5-line blocks on `py|rs|ts|tsx|js|jsx` non-test files. In deny mode it is an advisory hint; in shadow mode it is a shadow deny. The file-lines check duplicates SPEC-H45 T02's `dispatch_file_budget_hint` (`verify_rules.rs:435-465`), which already exists here.
4. **Bronze relaxation (fix C).** It removes `os.path.join` from `MARKERS`, replaces `path_piece` with `targets_protected`/`literal_pair_hits`, lexes JS regex literals instead of failing closed, and treats `/` after `/` or `=` as inert. This is the precision exemption SPEC-H46 §1.1/§4 rejected twice (Antigravity r1: 4 P0, 9 bypass classes). H46 instead made the deny name `os.path.join` and teach `d + '/a.csv'`.

## 2. Design Gate (deepest-module plan)

1. **T01 (fix A):** the counting rule lives in `verify_rules.rs` as one helper. `verify.rs` (740 lines) gains at most a call, so it stays ≤ 750 without removing blank lines.
2. **T02 (fix B):** `maybe_check_code_quality` plus helpers in `verify_rules.rs`, minus the file-lines check (H45 owns it). `dispatch_file_budget_hint` becomes `dispatch_quality_hints`, returning one merged `HintDelivery` (or shadow entries). The `hook_state.rs` change is only the renamed call (739 lines; H47/H49 also queue edits there).
3. **Fix C is not implemented here.** A read-only Antigravity adversarial review replays the H45/H46 bypass corpus against the patch's Bronze hunks. A PASS opens SPEC-H51b. A FAIL is recorded in §7, and the LiveBench FP class stays covered by H46's teaching hint.

## 3. Acceptance Criteria

- **AC-1 (stackless rules).** `// SPEC-H51:AC-1` in `verify_rules_tests.rs`: a stackless repo whose `verify_rules` are `["true", "echo ok"]` gets verify exit 0, receipt `verdict == "PASS"` and `tests_passed == 2`. With `["false"]`, it gets a non-zero exit and `tests_failed >= 1`. A repo with a Rust/Python stack keeps today's counts (an existing test stays green unedited).
- **AC-2 (code-quality hint).** `// SPEC-H51:AC-2` in `hook_tests.rs`: a Write of `src/mod.py` with a 50-line function emits `HG-RATCHET-FUNCTION-LINES` in `hook_events.jsonl` for `code_quality: deny` (hint) and `shadow` (`"shadow_of":"deny"`), and nothing for `off`. A second identical Write emits nothing (debounce). A test file emits nothing. A 760-line file still yields exactly one `HG-RATCHET-FILE-LINES` (no duplicate from the new check).
- **AC-3 (fix C decision).** Adversarial review report in `docs/reports/2026-12-08-spec-h51-bronze-review.md` with a per-hunk verdict and the replayed corpus; §7 records the outcome.

## 4. Non-Goals

- No Bronze decision change in this spec. No `MARKERS`/`protected_paths` change.
- No stop-gate blocking for code quality and no `ruff` integration (SPEC-H52).
- No change to H45's file-budget semantics or ids.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1 | `crates/hkit-cli/src/verify.rs` (`:613-629` only), `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/verify_rules_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-2 | `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/hook_state.rs` (the `dispatch_file_budget_hint` call only), `crates/hkit-cli/src/hook_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| R01 | AC-3 | read-only | Antigravity |

T01 and T02 both edit `verify_rules.rs` (disjoint additions). T01 merges first. T02 rebases onto it and goes after H47 T01 in the `hook_state.rs` queue.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08 r0: drafted from the LiveBench v3 status (`msg_8896f5d081ce`) and the saved patch.
- 2026-12-08 R01 (Antigravity, `ctx_2e36f73ade7f`): **REJECT all 4 Bronze hunks.** The patched build fails 2 hkit-core tests (`path_assembly_markers_are_protected`, `protected_trigger_matches_verdict`) and opens 60 P0 bypasses (12 os.path.join, 10 targets_protected, 15 JS regex lexer, 23 bronze_names `=`/mid_word). There is no safe subset. HEAD already allows `base + '/items'`, `d + '/wal.log'` and `x + '/y'`; only `os.path.join` stays denied, with H46's teaching hint. SPEC-H51b is not opened. Pre-existing gaps on HEAD (`.format()`/`%`-format assembly, `env -C=/`) go to a separate Bronze hardening spec, together with H46 §7's tail-literal gap. Report: `docs/reports/2026-12-08-spec-h51-bronze-review.md`.
- 2026-12-11: AC-3 guarded by `bronze_must_deny.rs` and covered by `docs/tasks/SPEC-H51/R01.md`; status `active`.
