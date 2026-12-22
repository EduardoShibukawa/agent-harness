---
type: Spec
id: SPEC-H45
title: Livebench Round 2 Integration and Line-Budget Scope
description: "Close the one defect class every SPEC-H39/H41 batch measured (an edit pushing a harness/*.py file past the 750-line cap, invisible to the ratchet and silent at edit time), and land the stranded Pi settle fix on current main."
rag_index: false
tags: [spec, ratchet, code-quality, livebench, pi]
related:
  - docs/reports/2026-12-02-feature-baseline.md
  - docs/reports/2026-12-02-atlas-ab.md
  - docs/specs/SPEC-H25-dogfood-cost-regressions.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H45 — Livebench Round 2 Integration and Line-Budget Scope

> **Baseline:** `main` @ `15f34f8`. **Stranded work:** branch `EduardoShibukawa/livebench-r2-wip` @ `f0a5712`. It preserves the uncommitted tree of the main checkout verbatim, never reviewed, on top of `01581cc` (the `pi_extension` settle fix, local only). **Port, do not merge.**

## 1. Context — evidence

1. **Line budget not scanned.** In SPEC-H39 (`2026-12-02-feature-baseline.md` §1) all 6 failures, and in SPEC-H41 (`2026-12-02-atlas-ab.md` §1) 21 of 22 failures, are one hidden test: an agent grew `harness/efficiency_eval.py` (744 lines) past the 750-line cap. `HG-RATCHET-FILE-LINES` never fired, because `BUILTIN_SLOP_ROOTS` (`crates/hkit-cli/src/verify.rs:53-59`) lacks `harness/`. `harness/scripts` was deleted by SPEC-H22. `src` stays, because product repos without `slop_roots` (SPEC-H07) rely on it.
2. **No signal before stop.** `hook stop` auto-verify runs `verify --diff` **without** `--ratchet` (`crates/hkit-cli/src/end_gate.rs:342`), and scoped-receipt reuse (`end_gate.rs:156-169`) can skip `hkit verify` entirely. So T01 alone does not stop an agent mid-run. The edit-time hint (T02) is the live signal. Adding `--ratchet` to the end gate is out of scope (§4).
3. **Hint cost precedent.** SPEC-H25 turned edit hints off by default because they cost tokens on every edit. The new hint fires **only** when the per-file hard cap that `verify --ratchet` enforces is breached.
4. **Stranded Pi fix.** `01581cc` blocks a premature Pi settle after a tooling-markup failure (`adapters/pi_extension{,.test}.ts`).

## 2. Design Gate (deepest-module plan)

1. **T01:** one const plus one test-table row. `BUILTIN_SLOP_ROOTS = ["adapters", "crates", "data-ml/src", "harness", "src"]`. Tests stay excluded by `is_test_path` (`verify.rs:245`). The scope-hash rebase (`HG-RATCHET-REBASE`) re-ratifies the baseline once. Cross-model review confirmed that every non-test `harness/**/*.py` is `<= 750` (largest is `harness/eval.py` at 747).
2. **T02:** cherry-pick `01581cc`. Add `maybe_check_file_budget` to `verify_rules.rs` (377L), reusing the refactor of `maybe_run_post_checks` (`verify_rules.rs:323-373`) into `touched_repo_file` + `debounce_file_hash` from `f0a5712`. It returns `None` unless `crate::verify::is_slop_scan_path(repo, &abs, &budget.scan_roots)` holds **and** `lines > slop_budget.max_file_lines`. A dispatch helper in `verify_rules.rs` maps the mode: `deny` gives a hint, `shadow` gives a shadow entry, `off` gives nothing. `hook_state.rs` (726L) gains `<= 8` lines. Not ported from the WIP: function-length, nesting, duplicate-block and suppression checks (they are not per-file verify gates), and the `verify.rs` stackless hunk (`d83e24c` already covers it).
3. **Removed from this spec after review:** the Bronze inline false-positive port. The `f0a5712` Bronze changes open write/delete bypasses on agent stores and regress `c7dd887`. The 5 real false positives left on `main` go to a separate spec with its own adversarial review.

## 3. Acceptance Criteria

- **AC-1 (harness/ scanned).** In a temp repo, `harness/x.py` with 751 lines fails `verify --ratchet` with `HG-RATCHET-FILE-LINES`; `harness/tests/test_x.py` with 751 lines does not. The scope-table row `("harness/eval.py", false)` at `verify_tests.rs:70` flips to `true`; every other row is unchanged.
- **AC-2 (repo stays green).** `cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .` (the worktree binary, not the installed `hkit`) passes on the T01 branch and prints one `HG-RATCHET-REBASE` line.
- **AC-3 (hard-cap hint, silent otherwise).** With `features.code_quality` = `deny`, a Write that leaves `src/mod.py` at 751 lines puts `additionalContext` naming `HG-RATCHET-FILE-LINES` on stdout and logs the rule in `hook_events.jsonl`, even when another post hint already fired. `shadow` logs `"shadow_of":"deny"` with `shadow_basis` null and prints no `additionalContext`. `off` does neither. **Nothing** is emitted for:
  - a 751-line file outside the scan roots (`docs/big.py`)
  - a 100-line file with one 60-line function
  - a 100-line file containing `# noqa`
  - re-writing identical bytes (debounce)
- **AC-4 (Pi settle fix).** `01581cc` applied unchanged; `bun test adapters/` passes.

## 4. Non-Goals

- No Bronze change (moved to a separate spec, see §2.3).
- No `--ratchet` in the end gate; no change to `slop_budget` defaults; no split of files near the cap.
- No function-length, nesting, duplicate-block or suppression hints.
- No merge of `livebench-r2-wip` or `spec-h42-bronze-os` as branches.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/verify.rs` (const only), `crates/hkit-cli/src/verify_tests.rs` | — |
| T02 | AC-3, AC-4 | `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/hook_state.rs`, `crates/hkit-cli/src/hook_tests.rs`, `adapters/pi_extension.ts`, `adapters/pi_extension.test.ts` | — |

T01 and T02 are disjoint and run in parallel on separate worktrees.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`, plus `bun test adapters/` for T02.

## 7. Log

- 2026-12-08: drafted by the coordinator; WIP preserved as `f0a5712`.
- 2026-12-08: delivered. T01 `925a296`; T02 `9909eaa` (the Pi settle fix, cherry-picked from `01581cc`), `4ef6db3` and `247b478` (review fixes: blank lines restored, plumbing in verify_rules.rs, no manual deny event, shadow_basis None, off returns early). A worker hang was an ENV_LOCK taken twice in one test; the coordinator found it with a stack sample. Gates on the combined branch: fmt, clippy, 684 Rust tests, 63 adapter tests. `hook_state.rs` is at 739 lines.
- 2026-12-08: Antigravity review (`run_e7896416b8df`): T01 PASS-with-fixes, T02 FAIL, T03 FAIL, with 7 P0. T01/T02 fixes applied without another round, because they are narrow (spec-review-loop cap). T03 removed: its findings were structural (4 bypass classes) and need a separate spec.
- 2026-12-11: AC-4 cited in `adapters/pi_extension.test.ts`; all four ACs cited and covered, status `active`. The removed Bronze T03 is replaced by SPEC-H58.
