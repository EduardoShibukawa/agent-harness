---
type: Spec
id: SPEC-H55
title: Tier-3 Mutation Testing Covers the Worker's Whole Diff and Joins the Merge Gate
description: "hkit verify --tier3 mutates only `git diff HEAD`, so a worker's committed slice yields NO_DIFF; its default budget is too small for a normal slice; it reads stale or partial cargo-mutants output; and its report gives counts but not the surviving mutants. Diff against the worktree's own base (SPEC-H50), fail closed on timeouts, list the survivors, kill the six real H53 survivors, and make the coordinator's merge gate run tier3 instead of hand-made mutants."
rag_index: false
tags: [spec, verify, mutation, cargo-mutants, merge-gate]
related:
  - docs/specs/SPEC-H50-diff-base-follows-worktree.md
  - docs/specs/SPEC-H53-code-quality-at-stop.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H55 — Tier-3 Mutation Testing in the Merge Gate

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` at `0c161f1`. **Owner request:** 2026-12-08 (session 6): "the mutants could be tests themselves instead of you doing it by hand". `cargo-mutants 27.1.0` is installed at `~/.cargo/bin` (owner-approved). **Review:** Antigravity cross-model review `.storage/handoff/spec-h55-review.md` (T01 PASS-with-fixes, T02 FAIL); all its findings F1–F9 are applied here.

## 1. Context — evidence

1. Sessions 5–6: the coordinator checked every merge with hand-made mutants (edit a worktree copy, run `cargo test`). It found a real weak test (SPEC-H53 T01 `207c48a`: the rename test passed with the skip removed). The work is slow and manual.
2. Calibration (session 6): `cargo mutants --in-diff <H53 diff c861302..c815e9b> -j 4` produced 39 mutants in 8 min (baseline 15 s build + 70 s test): 28 caught, 7 missed, 4 unviable. Results: `.storage/verify/tier3-calib/mutants.out/`.
   - 6 survivors are real test gaps: `stop_quality.rs:27` `&`→`|` and `&`→`^` in `is_executable` (no test puts a non-executable `ruff` on `PATH`); `:49` `entry.len() < 3` → `==` and → `<=` in `parse_porcelain_z` (no short-entry test; a 3-byte entry such as `"?? "` yields an empty path today); `:90` and `:93` `&&`→`||` in the `ruff_findings` summary-line filter (no test emits a real finding that contains `" error"` or `"fixable"`, which `||` would wrongly drop).
   - 1 is host-equivalent: `:33` `delete !` sits in the `#[cfg(not(unix))]` branch, which is compiled out on Unix hosts.
   - cargo-mutants does NOT generate statement deletion or method swaps (`contains`→`starts_with`); those found the `207c48a` weakness. Hand-made mutants stay as a targeted complement.
3. `crates/hkit-cli/src/mutation.rs` (315 lines):
   - `run_tier3` takes changed paths from `util::collect_changed_paths` (uncommitted only) and `run_cargo_mutants` writes `git diff HEAD` as the patch. After a worker commits, both are empty and tier3 reports `NO_DIFF`.
   - Defaults are `-j 2` and `DEFAULT_BUDGET_SECS = 600`; the H53 slice needs ≈ 16 min at `-j 2`.
   - It never clears an old `.storage/verify/tier3/mutants.out`, and it ignores `run_cmd_bounded`'s result. cargo-mutants 27 exits 0 without writing `outcomes.json` when the diff has no mutable code (`NoMutants`/`EmptyDiff`/`NoSourceFiles`, e.g. a test-only slice), which tier3 reports as `TOOL_ERROR` (or as stale counts from an earlier run). `outcomes.json` is written incrementally, so a budget kill leaves partial counts that can read as `PASS`.
4. `report.json` and the stdout line give only counts; the survivor list is in `mutants.out/missed.txt` and `timeout.txt`, which nobody reads.
5. `verify_rules::changed_paths_with_branch_commits(repo)` (SPEC-H42/H50) already returns uncommitted paths plus the files committed since `diff_base(repo)` (worktree base `branch.<name>.base`, then `main`, then `origin/main`).
6. `main.rs` `run_verify` runs tier3 even when verify already failed, wasting minutes mutating broken code.

## 2. Design Gate (deepest-module plan)

1. Diff scope (`mutation.rs`):
   - Changed paths: `crate::verify_rules::changed_paths_with_branch_commits(&repo)` replaces `util::collect_changed_paths`, so `verify --diff` and `verify --tier3` share one branch-diff meaning.
   - Patch: an extracted `fn build_diff_patch(repo: &Path, base: Option<&str>) -> Option<String>` runs `git diff --no-ext-diff --src-prefix=a/ --dst-prefix=b/ --end-of-options <base> --` (base commit against the working tree: the worker's commits plus uncommitted edits), with `HEAD` when `base` is `None`; `base` is `verify_rules::diff_base(&repo)`. The fixed prefixes and `--no-ext-diff` keep the patch readable by cargo-mutants whatever the user's git config.
2. Jobs and budget: `HKIT_TIER3_JOBS` (positive integer), default `4`, read like `budget_secs`; `DEFAULT_BUDGET_SECS` becomes `1800`.
3. Running and reading cargo-mutants:
   - Before the run, remove any old `.storage/verify/tier3/mutants.out`.
   - Keep `run_cmd_bounded`'s `(ok, stdout)` and decide with a pure `fn interpret_run(timed_out: bool, ran_ok: bool, outcomes: Option<&str>) -> Option<(u64, u64)>`: timed out → `None` (`TOOL_ERROR`, partial counts are never read); `outcomes` present → `Some(parse_outcomes(..))`; absent and `ran_ok` → `Some((0, 0))` (`NO_MUTANTS`, exit 0); absent and not `ran_ok` → `None`.
   - Survivors: a pure `fn parse_survivors(missed: &str, timeout: &str) -> Vec<String>` (trimmed, non-empty, in order, at most 50) reads `mutants.out/missed.txt` and `timeout.txt`. `report.json` gets `"survivors": [...]`, and each survivor prints as `tier3: missed <line>` after the summary line.
4. `main.rs` `run_verify`: run tier3 only when verify returned `0` (`if tier3 && code == 0`).
5. Equivalent mutants: a checked-in `.cargo/mutants.toml` with
   `exclude_re = ["crates/hkit-cli/src/stop_quality\\.rs:[0-9]+:[0-9]+: delete ! in is_executable"]`
   and a comment that the `#[cfg(not(unix))]` branch is compiled out on Unix hosts. The pattern is narrow (only `delete !`, so the real `:27` and `:23` mutants stay active) and line-independent. No `mutants` crate dependency, no `#[mutants::skip]`.
6. H53 survivors: `stop_quality.rs:49` changes from `entry.len() < 3` to `entry.len() < 4` (a valid `XY <path>` entry has a non-empty path; this fixes the empty-path case instead of locking it in a test), plus tests in `stop_quality_tests.rs` that kill all six real survivors.
7. Process: `templates/validator_rubric.md` Gate 2 "Mutation Sanity Check" names the command `hkit verify --diff --tier3`, run in the worker worktree before merge, with every survivor killed by a new test or listed as equivalent in `.cargo/mutants.toml` with a reason. The coordinator runs it at review time, one run at a time (parallel workers must not each spawn `-j 4` builds). Hand-made mutants remain for statement deletion and method swaps.

## 3. Acceptance Criteria

- **AC-1 (diff base).** `// SPEC-H55:AC-1` in a new `crates/hkit-cli/src/mutation_tests.rs`: a temp git repo with `main`, a stacked branch `parent` that commits `old.rs`, and a worker branch `w` from `parent` with `branch.w.base = refs/heads/parent` that commits `new.rs`, worktree clean. The changed-path set tier3 uses contains `new.rs` and not `old.rs`; `build_diff_patch(repo, diff_base(repo).as_deref())` is a non-empty unified diff that mentions `b/new.rs` and not `old.rs`; `build_diff_patch(repo, None)` is empty on the clean worktree. No cargo-mutants spawn (`util::enhanced_path` adds `~/.cargo/bin`, so do not call `run_tier3` itself).
- **AC-2 (survivors and run outcome).** `// SPEC-H55:AC-2` in `mutation_tests.rs`: `parse_survivors("a.rs:1:1: x\n\nb.rs:2:2: y\n", "c.rs:3:3: z\n")` is the three lines in order; 60 input lines give exactly 50. `interpret_run(true, false, Some(partial))` is `None`; `interpret_run(false, true, None)` is `Some((0, 0))`; `interpret_run(false, false, None)` is `None`. `finish` on a temp repo writes `.storage/verify/tier3/report.json` whose `survivors` holds the given list.
- **AC-3 (jobs and budget).** `// SPEC-H55:AC-3` in `mutation_tests.rs`: with `HKIT_TIER3_JOBS` unset the jobs value is `4`, with `"8"` it is `8`, with `"0"` or `"x"` it is `4`; with `HKIT_TIER3_BUDGET_SECS` unset `budget_secs()` is `1800`. Both variables are unset/set under `crate::tests::ENV_LOCK` with an RAII guard that restores them on drop (like `EnvOff` in `stop_quality_cap_tests.rs`).
- **AC-4 (H53 survivors killed).** `// SPEC-H55:AC-4` in `crates/hkit-cli/src/stop_quality_tests.rs`, `#[cfg(unix)]` where file modes are used, with a hermetic `PATH` (only the temp bin dir plus a symlinked `git`, like the existing AC-2 ruff tests):
  - a non-executable `ruff` (mode `0o644`) as the only `ruff` on `PATH` is ignored: a clean file gives `raw` unchanged;
  - `parse_porcelain_z("x\0?? \0?? a.py\0")` is `["a.py"]` without panicking (skips the 1-byte and the empty-path 3-byte entry; the existing `" M a"` test then kills `<`→`<=`);
  - a fake ruff printing two real findings that contain `" error"` and `"fixable"` (`app.py:1:1: E999 Syntax error` and `app.py:2:1: RUF100 unfixable noqa`) plus the summary lines `Found 2 errors.` and `[*] 1 fixable with the --fix option.` gives a deny whose reason starts with `2 code-quality findings` and contains both real findings.
  - Coordinator check after T02: `cargo mutants --in-diff <git diff c861302..HEAD -- crates/hkit-cli/src/stop_quality.rs>` reports 0 missed (the `:33` mutant excluded by `.cargo/mutants.toml`).

## 4. Non-Goals

- No `mutmut` changes; no cargo-mutants install step in `mise` or `install-user` (a missing tool stays `SKIPPED_TOOL_MISSING`).
- No change to `THRESHOLD_PCT`, `CRITICAL_PREFIXES` or `score_gate`; tier3 stays opt-in (`--tier3`).
- No statement-deletion mutator of our own; hand-made mutants stay for those.
- No new harness.yaml keys (jobs and budget stay env-driven).
- No other change to `stop_quality.rs` than line 49.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2, AC-3 | `crates/hkit-cli/src/mutation.rs` (move the inline `mod tests` to the new file; `mutation.rs` has `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]`, so wire it with `#[cfg(test)] #[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] #[path = "mutation_tests.rs"] mod tests;`), new `crates/hkit-cli/src/mutation_tests.rs`, `crates/hkit-cli/src/main.rs` (`run_verify` line only) | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-4 | `crates/hkit-cli/src/stop_quality.rs` (line 49 only), `crates/hkit-cli/src/stop_quality_tests.rs`, new `.cargo/mutants.toml`, `templates/validator_rubric.md` (Gate 2 line only) | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

T01 and T02 are disjoint and can run in parallel.

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file ≤ 750 lines. Coordinator: run `hkit verify --diff --tier3` (built from T01) in the T01 worktree **before** merging it, to see the branch-base diff and the survivor list work on a committed slice; after T02 merges, run the AC-4 `cargo mutants` check and confirm 0 missed.

## 7. Outcome

Merged 2026-12-08 (session 6): T02 `a622184` (stop_quality.rs:49 `< 4`, AC-4 tests, `.cargo/mutants.toml`, rubric Gate 2); T01 `d3024d9` (pure test move) + `fe1bc57` (base diff, jobs/budget, fail-closed run interpretation, survivors) + `1c9c549` (review fixes: mutmut no longer reads cargo survivors, stdout-only diff, `should_run_tier3`, `interpret_run(stdout, ..)`, spawn-only functions excluded in `.cargo/mutants.toml`). 443 hkit-cli tests green.

The coordinator's checks used the new tool instead of hand-made mutants:
- AC-4: `cargo mutants` on `stop_quality.rs` → 34 mutants, 33 caught, 0 missed (`:33` excluded as host-equivalent).
- §6: the T01 build's `hkit verify --diff --tier3` on its own committed slice (formerly `NO_DIFF`) → first run 52 mutants, 21 caught, 31 missed, which drove the review-fix commit; rerun → 43 caught, 0 missed.

Note: the status was `PASS` even at 40% because the score threshold applies to critical files only; the merge gate reads the survivor list (rubric Gate 2), not the status.
