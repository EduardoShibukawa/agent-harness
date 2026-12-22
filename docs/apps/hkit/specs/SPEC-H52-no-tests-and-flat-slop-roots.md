---
type: Spec
id: SPEC-H52
title: Pytest "No Tests Ran" Is Not a Broken Test, and Flat Python Projects Get a Slop Scope
description: "LiveBench v3: pytest exit 5 in a repo without tests is counted as one failed test, so the stop gate tells the agent to fix failures that do not exist and every completion_proof arm timed out on e1_etl_pipeline. Flat Python projects (etl.py at the root) fall outside BUILTIN_SLOP_ROOTS, so neither the ratchet nor the PostToolUse code-quality hint sees them."
rag_index: false
tags: [spec, verify, stop-gate, code-quality, livebench]
related:
  - docs/specs/SPEC-H51-livebench-local-fixes.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3]
---

# SPEC-H52 — No-Tests Is Not a Failure; Flat Python Slop Scope

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` @ `1b48298`. **Source:** LiveBench session report `msg_8896f5d081ce` §3.1–3.2 and `llm-homelab/bench/livebench/runs_hkit_toggles_v3/REPORT_POST_FIX.md`. **Owner approval:** 2026-12-08 (session 3).

## 1. Context — evidence

1. **pytest exit 5.** `e1_etl_pipeline` ships only `etl.py`. `uv run pytest -q` exits 5 with `no tests ran in 0.00s`. `verify.rs` (stack loop, `if !ok { all_ok = false; if p == 0 && f == 0 { total_failed += 1 } }`) turns that into `failed=1`, and the stop gate answers `HG-STOP-VERDICT-FAIL` with "Fix the failing checks listed above". In `12_all_deny/pi-hkit_e1_etl_pipeline.live.txt` the agent reads `no tests ran` 30+ times and concludes "the hook is reporting the harness's own verification tests"; all five `completion_proof` arms hit the 600 s timeout on e1. The real fix the agent needs to hear: "there are no tests; add one".
2. **Flat Python scope.** `BUILTIN_SLOP_ROOTS = ["adapters", "crates", "data-ml/src", "harness", "src"]` (`verify.rs:54`). With no `scan_roots` configured, `is_slop_scan_path` (`verify.rs:236`) rejects `etl.py`, `logq.py`, `server.py` at the repo root. `post_quality.rs:246` uses the same predicate, so the SPEC-H51 code-quality hint never fires on those tasks either.
3. **`verify.rs` is 749 lines.** Item 1 needs new lines there. Per `templates/worker_brief.md` §7 (split, never squeeze), T01 first moves the stack-command loop and its counting helpers into a new module.

## 2. Design Gate (deepest-module plan)

1. **T01a (pure move, own commit):** new `crates/hkit-cli/src/verify_stacks.rs` owns `run_command_string`, `count_line`, `count_test_outcomes` and the per-stack command loop as `run_stacks(...) -> StackRun { ok, passed, failed, no_tests: Vec<String>, logs, cmds_ran }`. `verify.rs` calls it. No behavior change; every existing test stays green unedited (callers of `count_test_outcomes` re-import from the new path).
2. **T01b (behavior):** in `run_stacks`, a command that fails with 0/0 counts AND whose output matches the pure helper `is_no_tests_output` (`no tests ran` or `collected 0 items`) adds no synthetic failure; its command string goes to `no_tests`. `all_ok` still becomes false (fail-closed: zero tests is never a PASS). `verify.rs` appends `no_tests=HG-VERIFY-NO-TESTS` to the receipt `summary` and a log line `[hkit HG-VERIFY-NO-TESTS] '<cmd>' collected no tests — nothing is broken; add a test file (for example tests/test_<module>.py) that exercises your change`.
3. **Stop gate (`hkit-core/hooks.rs` `evaluate_stop_gate`):** when `r.summary` contains `HG-VERIFY-NO-TESTS` and the receipt is not tampered, deny with id `HG-STOP-ZERO-TESTS` (not `VERDICT-FAIL`), and remediation "The test runner collected no tests; nothing is failing. Add a test file that exercises your change (for example tests/test_<module>.py), then finish again." `end_gate.rs` already treats `HG-STOP-ZERO-TESTS` like `VERDICT-FAIL` (re-verify), so no change there.
4. **T02 (slop scope):** in `is_slop_scan_path`, when `roots` is empty and none of `BUILTIN_SLOP_ROOTS` exists as a directory under `repo`, a non-test file directly at the repo root (one path component) is in scope. `compute_scope_hash` must change when the fallback is active (take `repo`, or the effective-roots list), so a ratchet baseline written under the old scope reads as a scope change, not a regression. The helper that decides the fallback lives outside `verify.rs` if `verify.rs` lacks room after T01.

## 3. Acceptance Criteria

- **AC-1 (no tests is its own case).** `// SPEC-H52:AC-1` in `crates/hkit-cli/src/verify_stacks_tests.rs`: `is_no_tests_output` is true for `no tests ran in 0.00s` and `collected 0 items`, false for `1 failed, 2 passed` and for `error: could not compile`. A stack run where a command fails with output `no tests ran in 0.00s` yields `failed == 0`, `ok == false`, `no_tests == [cmd]`. A command failing with `error: could not compile` (0/0, no marker) still yields `failed == 1`. Verify on a temp Python repo (pyproject + `etl.py`, no tests, `verify_commands` overridden in `harness.yaml` to a command printing `no tests ran in 0.00s` and exiting 5) exits non-zero; receipt `verdict == "FAIL"`, `tests_failed == 0`, summary contains `HG-VERIFY-NO-TESTS`.
- **AC-2 (stop names the real problem).** `// SPEC-H52:AC-2` in `crates/hkit-core/src/hooks.rs` tests: a correctly hashed receipt with `verdict == "FAIL"`, `tests_run == 0`, summary containing `HG-VERIFY-NO-TESTS` gets `HG-STOP-ZERO-TESTS` and a remediation containing `no tests` and `Add a test file`. The same receipt without the marker still gets `HG-STOP-VERDICT-FAIL` (existing tests stay green unedited). A tampered receipt with the marker still gets `HG-STOP-TAMPERED-RECEIPT`.
- **AC-3 (flat Python scope).** `// SPEC-H52:AC-3` in a test file next to the code: with empty roots, a repo holding only `etl.py` and `test_etl.py` at the root has `etl.py` in scope and `test_etl.py` out; `pkg/x.py` is out. A repo that also has `src/` keeps today's behavior (`etl.py` out, `src/a.py` in). Configured `scan_roots` disable the fallback. `compute_scope_hash` differs between the two repos. A PostToolUse Write of a root `etl.py` holding a 50-line function in a flat repo with `code_quality: deny` emits `HG-RATCHET-FUNCTION-LINES`.

## 4. Non-Goals

- `HG-STOP-ZERO-TESTS` / `VERDICT-FAIL` stay deny: zero tests never passes (Invariant 5). No new stop-retry cap (the `stop_gate.json` cap in `hook_state.rs` already exists).
- No `ruff` on pyproject-less repos and no code-quality blocking at stop (SPEC-H53, to be written).
- No change to `BUILTIN_SLOP_ROOTS` itself, to Bronze, or to `end_gate.rs`.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/verify.rs`, new `crates/hkit-cli/src/verify_stacks.rs`, new `crates/hkit-cli/src/verify_stacks_tests.rs`, `crates/hkit-cli/src/main.rs` (mod line), `crates/hkit-core/src/hooks.rs`, `crates/hkit-core/src/feature_catalog.json` (only if a catalog test demands the new id) | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-3 | `crates/hkit-cli/src/verify.rs` (`is_slop_scan_path`, `compute_scope_hash` only), one new test file, `crates/hkit-cli/src/hook_tests.rs` or a new hook test file | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

T02 starts after T01 merges (both touch `verify.rs`).

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file `wc -l` ≤ 750.

## 7. Outcome

Merged 2026-12-08 (session 5): T01 `de83c11` (pure move to `verify_stacks.rs`) + `63ad606` (no-tests case, `HG-STOP-ZERO-TESTS` remediation); T02 `045eff7` (`slop_scope.rs` flat-root fallback, scope hash `<flat-root>`). Coordinator mutation checks on `is_no_tests_output`, the stop-gate branch, `flat_root_fallback` in `is_slop_scan_path` and the scope-hash branch all killed by AC tests. 416 hkit-cli tests green. Stays `draft`: the AC-2 test lives in the inline `mod hook_tests` of `hooks.rs`, which the docs contract does not read as a test file.
- 2026-12-11: AC-2 tests moved to `crates/hkit-core/src/hooks_tests.rs`, so the docs contract reads the citation; status `active`.
