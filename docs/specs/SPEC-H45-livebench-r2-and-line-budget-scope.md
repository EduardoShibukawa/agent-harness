---
type: Spec
id: SPEC-H45
title: Livebench Round 2 Integration and Line-Budget Scope
description: "Close the one defect class every SPEC-H39/H41 batch measured (an edit pushing a harness/*.py file past the 750-line cap, invisible to the ratchet), and land the stranded livebench round-2 work (PostToolUse budget hint, Pi settle fix, Bronze inline false positives) on current main without loosening any frozen Bronze deny."
rag_index: false
tags: [spec, ratchet, code-quality, bronze, livebench, pi]
related:
  - docs/reports/2026-12-02-feature-baseline.md
  - docs/reports/2026-12-02-atlas-ab.md
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
  - docs/specs/SPEC-H25-dogfood-cost-regressions.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: draft
acs: [AC-1, AC-2, AC-3, AC-4, AC-5, AC-6]
---

# SPEC-H45 — Livebench Round 2 Integration and Line-Budget Scope

> **Baseline:** `main` @ `15f34f8`. **Source of the stranded work:** branch `EduardoShibukawa/livebench-r2-wip` @ `f0a5712` (uncommitted tree of the main checkout, preserved verbatim, never reviewed) on top of `01581cc` (`pi_extension` settle fix, local only). That branch is 11 commits behind `main`; `verify_rules.rs` and `bronze_script.rs` conflict. **Port, do not merge:** each task re-applies only its slice onto `main`.

## 1. Context — evidence

1. **Line budget not scanned.** In SPEC-H39 (`2026-12-02-feature-baseline.md` §1) all 6 failures, and in SPEC-H41 (`2026-12-02-atlas-ab.md` §1) 21 of 22 failures, are one hidden test: an agent grew `harness/efficiency_eval.py` (744 lines) past the 750-line cap. `HG-RATCHET-FILE-LINES` never fired because `BUILTIN_SLOP_ROOTS` (`crates/hkit-cli/src/verify.rs:53-59`) lists `adapters`, `crates`, `data-ml/src`, `harness/scripts`, `src`. `harness/` itself is missing; `harness/scripts` was deleted by SPEC-H22. `src` stays: product repos without `slop_roots` (SPEC-H07) rely on it.
2. **No signal before stop.** Even when scanned, the cap only fails at `hkit verify`. The WIP adds a debounced PostToolUse check (`maybe_check_code_quality`) that tells the agent at edit time.
3. **Stranded fixes.** `01581cc` blocks a premature Pi settle after a tooling-markup failure (+87/+63 lines in `adapters/pi_extension{,.test}.ts`). The WIP also carries Bronze false-positive fixes for inline scripts: JS regex literals, `os.path.join(var, 'x.csv')`, `d + '/wal.log'`, sed `s/k=//`, and `--flag=value` operands. The WIP's `verify.rs` stackless-count hunk duplicates `d83e24c`, already on `main`.
4. **Hint cost precedent.** SPEC-H25 turned edit hints off by default because they cost tokens on every edit. A new PostToolUse hint must stay silent unless `verify` would fail anyway.

## 2. Design Gate (deepest-module plan)

1. **T01 (ratchet scope):** edit one const. `BUILTIN_SLOP_ROOTS = ["adapters", "crates", "data-ml/src", "harness", "src"]` (`harness` replaces `harness/scripts`). Tests stay excluded by `is_test_path` (`verify.rs:239`). The scope-hash rebase (`HG-RATCHET-REBASE`) re-ratifies the baseline once.
2. **T02 (budget hint + Pi fix):** cherry-pick `01581cc`. Port `touched_repo_file`, `debounce_file_hash` and `maybe_check_code_quality` into `verify_rules.rs` (377L). The hint reports **only hard-budget breaches that `verify --ratchet` would deny**: file lines over `slop_budget.max_file_lines` and suppressions over `slop_budget.max_suppressions`. The WIP's function-length (45), nesting (4) and duplicate-block heuristics are **deleted, not ported**: they are not gates, so they are hint noise (point 4). `hook_state.rs` (726L) gains at most 20 lines; move the shadow/hint branching into `verify_rules.rs` if needed to stay `<= 750`. Drop the WIP `verify.rs` hunk.
3. **T03 (Bronze inline precision):** port the WIP `bronze_names.rs`/`bronze_script.rs` changes. Where the WIP rewrote an existing unit "hit" case, the old case stays a must-deny unless it is listed in AC-5 as a residual extension.
4. **Untouched:** `hooks.rs`, `hook_bronze.rs`, `bronze_os.rs`, `protected_paths`, every frozen `crates/hkit-core/tests/bronze_*.rs` and `crates/hkit-cli/tests/bronze_host*.rs`.

## 3. Acceptance Criteria

- **AC-1 (harness/ scanned).** A temp repo with `harness/x.py` of 751 lines fails `hkit verify --ratchet` with `HG-RATCHET-FILE-LINES`; `harness/tests/test_x.py` of 751 lines does not; `src/` stays a built-in root. Test in `crates/hkit-cli/src/verify_tests.rs`; the scope table in `test_slop_scan_scope_excludes_tests_and_bronze_adjacent_trees` (`verify_tests.rs:56`) gains `harness/eval.py` → true.
- **AC-2 (repo stays green).** `hkit verify --diff --ratchet --layer all --repo .` passes on the T01 branch (one `HG-RATCHET-REBASE` line is expected). If any `harness/**/*.py` non-test file breaches a hard cap, T01 reports it and stops. It does not raise the budget.
- **AC-3 (budget hint, silent otherwise).** With `features.code_quality` = `deny`, a Write that leaves `src/mod.py` at 751 lines emits one PostToolUse hint with `HG-RATCHET-FILE-LINES` in `hook_events.jsonl`. `shadow` logs it with `"shadow_of":"deny"` and shows no text. `off` emits nothing. A 60-line function in a 100-line file emits **nothing** in any mode. Re-writing identical bytes emits nothing (debounce). Tests in `crates/hkit-cli/src/hook_tests.rs`.
- **AC-4 (Pi settle fix).** `01581cc` applied unchanged; `bun test adapters/pi_extension.test.ts` passes.
- **AC-5 (Bronze inline false positives closed).** New frozen file `crates/hkit-core/tests/bronze_h45.rs`, committed first as `test(SPEC-H45 T03): RED`. It has two lists.
  - **Must allow:** `p = base + '/items'`; `p = d + '/wal.log'`; `os.path.join(inp, 'a.csv')`; JS `hex.match(/\w\w/g)`; the WIP's three `denied(...)` commands verbatim (python heredoc with `tempfile` + `wal.log`; `node -e` regex; `sed 's/sha256=//'`).
  - **Must deny:** every SPEC-H43 AC-3 case (incl. `os.path.join(os.sep, 'Users', 'shibuka', '.claude', 'projects')`), `p = f'/Users/{x}'`, `p = x + '/opencode.db'`, `os.path.join(h, '.claude', 'projects')`, `open(os.path.join(home, 'Projetos', 'alti', 'x'), 'w')`, `cp a --target-directory=/Users/shibuka/.claude/projects`, `X=/Users/shibuka/.claude/projects; rm -rf $X`.
  - **Residual extension (judge must accept or reject):** `f'/tmp/{x}'`, `x + '/y'` and `os.path.join(a, b)`, all with variable-only or non-protected parts, move from deny to allow. Same class as the SPEC-H43 §4 residual (no protected literal fragment).
- **AC-6 (nothing else moves).** Every existing frozen Bronze suite, `bronze_tests.rs`, `shell_policy_tests.rs` and `harness/tests/test_bronze_replay.py` passes **unedited**. Replaying the local SPEC-H39 ablation runs through `harness/bronze_replay.py` gives 0 new denies.

## 4. Non-Goals

- No change to `protected_paths`, deny texts, the OS layer, `safety` non-toggleability or `completion_proof`.
- No function-length, nesting or duplicate-block hints (deleted from the WIP on purpose; see §2.2).
- No raise of `max_file_lines`; no split of files near the cap (a separate subtraction spec, if wanted).
- No merge of `livebench-r2-wip` or `spec-h42-bronze-os` as branches.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/verify.rs` (const only), `crates/hkit-cli/src/verify_tests.rs` | — |
| T02 | AC-3, AC-4 | `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/hook_state.rs`, `crates/hkit-cli/src/hook_tests.rs`, `adapters/pi_extension.ts`, `adapters/pi_extension.test.ts` | — |
| T03 | AC-5, AC-6 | `crates/hkit-core/tests/bronze_h45.rs` (frozen), `crates/hkit-core/src/bronze_names.rs`, `crates/hkit-core/src/bronze_script.rs` | — |

T01–T03 are disjoint and run in parallel on separate worktrees from `main`. T03 gets an adversarial Antigravity review of its diff before merge (SPEC-H43 precedent).

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && hkit verify --diff --ratchet --layer all --repo .`, plus `bun test adapters/` for T02.

## 7. Log

- 2026-12-08: drafted by the coordinator from the state analysis; WIP preserved as `f0a5712`.
