---
type: Spec
id: SPEC-H55
title: Tier-3 Mutation Testing Covers the Worker's Whole Diff and Joins the Merge Gate
description: "hkit verify --tier3 mutates only `git diff HEAD`, so a worker's committed slice yields NO_DIFF, its default budget is too small for a normal slice, and its report gives counts but not the surviving mutants. Diff against the worktree's own base (SPEC-H50 diff_base), make jobs and budget fit a real slice, list the survivors, kill the five real H53 survivors, and make the coordinator's merge gate run tier3 instead of hand-made mutants."
rag_index: false
tags: [spec, verify, mutation, cargo-mutants, merge-gate]
related:
  - docs/specs/SPEC-H50-diff-base-follows-worktree.md
  - docs/specs/SPEC-H53-code-quality-at-stop.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H55 — Tier-3 Mutation Testing in the Merge Gate

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` at `79fdfaa` (after SPEC-H53). **Owner request:** 2026-12-08 (session 6): "the mutants could be tests themselves instead of you doing it by hand". `cargo-mutants 27.1.0` is installed at `~/.cargo/bin` (owner-approved).

## 1. Context — evidence

1. Sessions 5–6: the coordinator checked every merge with hand-made mutants (edit a worktree copy, run `cargo test`). It found a real weak test (SPEC-H53 T01 `207c48a`: the rename test passed with the skip removed). The work is slow and manual.
2. Calibration (session 6): `cargo mutants --in-diff <H53 diff c861302..c815e9b> -j 4` produced 39 mutants in 8 min (baseline 15 s build + 70 s test): 28 caught, 7 missed, 4 unviable. Results: `.storage/verify/tier3-calib/mutants.out/`.
   - 5 survivors are real test gaps: `stop_quality.rs:27` `&`→`|`/`^` in `is_executable` (no test puts a non-executable `ruff` on `PATH`); `:49` `entry.len() < 3` → `==`/`<=` in `parse_porcelain_z` (no short-entry test; `== 3` would panic on slicing `"x"`); `:90` and `:93` `&&`→`||` in the `ruff_findings` summary-line filter (the fake ruff never prints `Found N errors` or `[*] N fixable`).
   - 1 is equivalent: `:33` `delete !` sits in the `#[cfg(not(unix))]` branch, which never compiles on the supported hosts.
   - It does NOT generate statement deletion or method swaps (`contains`→`starts_with`); those found the `207c48a` weakness. Hand-made mutants stay as a targeted complement.
3. `crates/hkit-cli/src/mutation.rs` (315 lines) `run_cargo_mutants` writes `git diff HEAD` as the patch: after a worker commits, the diff is empty and tier3 reports `NO_DIFF`. Defaults are `-j 2` and `DEFAULT_BUDGET_SECS = 600`; with `-j 2` the H53 slice needs ≈ 16 min, so the budget kills it and the missing `outcomes.json` becomes `TOOL_ERROR`.
4. `report.json` and the stdout line give only counts; the survivor list is in `mutants.out/missed.txt`, which nobody reads.
5. `verify_rules::diff_base(repo)` (SPEC-H50) already resolves the worktree's own base (`branch.<name>.base`, then `main`, then `origin/main`) as a validated ancestor OID.

## 2. Design Gate (deepest-module plan)

1. `mutation.rs`: resolve `base = verify_rules::diff_base(repo)` once in `run_tier3`.
   - Changed paths: today's `util::collect_changed_paths(repo)` (uncommitted and untracked) UNION `git diff --name-only <base>` when `base` is `Some`, sorted and deduplicated. Without this, a clean worktree after the worker's commit is still `NO_DIFF` before any patch is built.
   - `run_cargo_mutants`: the patch is `git diff <base>` (base commit against the working tree: the worker's commits plus uncommitted edits); with `None`, keep `git diff HEAD`. Extract the argv choice as a pure `fn patch_args(base: Option<&str>) -> Vec<String>`.
2. Jobs: `HKIT_TIER3_JOBS` (positive integer), default `4`; read like `budget_secs`. `DEFAULT_BUDGET_SECS` becomes `1800`.
3. Survivors: after the run, read `mutants.out/missed.txt` and `mutants.out/timeout.txt` (one mutant per line) with a pure `fn parse_survivors(missed: &str, timeout: &str) -> Vec<String>` (trimmed, non-empty, at most 50). Add `"survivors": [...]` to `report.json`, and print each survivor as `tier3: missed <line>` after the summary line. A run with no output files keeps today's `TOOL_ERROR`.
4. Equivalent mutants: a checked-in `.cargo/mutants.toml` with `exclude_re` for the `#[cfg(not(unix))]` branch of `stop_quality.rs` `is_executable`, each entry with a comment saying why it is equivalent. No `mutants` crate dependency, no `#[mutants::skip]`.
5. H53 survivors: tests that kill the 5 real survivors (§1 item 2), in `stop_quality_tests.rs`, with no change to `stop_quality.rs` logic.
6. Process: `templates/validator_rubric.md` Gate 2 "Mutation Sanity Check" names the command: `hkit verify --tier3` in the worker worktree, with every survivor either killed by a new test or listed as equivalent in `.cargo/mutants.toml` with a reason. The coordinator runs it at review time (one run at a time, so parallel workers do not each spawn `-j 4` builds). Hand-made mutants remain for statement deletion and method swaps.

## 3. Acceptance Criteria

- **AC-1 (diff base).** `// SPEC-H55:AC-1` in a new `crates/hkit-cli/src/mutation_tests.rs`: `patch_args(Some("abc123"))` is `["diff", "abc123"]` and `patch_args(None)` is `["diff", "HEAD"]`. In a temp git repo with a base commit, a branch whose config sets `branch.<name>.base`, and one committed `.rs` change on that branch with a clean worktree, the changed-path set that `run_tier3` uses is non-empty, so the run does not stop at `NO_DIFF` (assert through the extracted function that decides `NO_DIFF`; do not spawn cargo-mutants).
- **AC-2 (survivors).** `// SPEC-H55:AC-2` in `mutation_tests.rs`: `parse_survivors("a.rs:1:1: x\n\nb.rs:2:2: y\n", "c.rs:3:3: z\n")` is the three lines in order; 60 input lines give exactly 50. The `report.json` builder includes `survivors`.
- **AC-3 (jobs and budget).** `// SPEC-H55:AC-3` in `mutation_tests.rs`: with `HKIT_TIER3_JOBS` unset the jobs value is `4`, with `"8"` it is `8`, with `"0"` or `"x"` it is `4`; the default budget is `1800`. Env-changing tests take `crate::tests::ENV_LOCK` once.
- **AC-4 (H53 survivors killed).** `// SPEC-H55:AC-4` in `crates/hkit-cli/src/stop_quality_tests.rs`: a non-executable `ruff` first on `PATH` (mode `0o644`) is ignored (`raw` unchanged for a clean file); `parse_porcelain_z("x\0?? a.py\0")` is `["a.py"]` without panicking; a fake ruff printing a finding plus `Found 1 error.` and `[*] 1 fixable with the --fix option.` yields a deny whose findings count is 1. The coordinator's check: `cargo mutants --in-diff <git diff c861302..HEAD -- crates/hkit-cli/src/stop_quality.rs>` reports 0 missed.

## 4. Non-Goals

- No `mutmut` changes; no cargo-mutants install step in `mise` or `install-user` (the tool is optional and fails as `SKIPPED_TOOL_MISSING` today).
- No change to `THRESHOLD_PCT`, `CRITICAL_PREFIXES`, `score_gate`, or the verify ladder; tier3 stays opt-in (`--tier3`).
- No statement-deletion mutator of our own; hand-made mutants stay for those.
- No new harness.yaml keys (jobs and budget stay env-driven like today's budget).

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2, AC-3 | `crates/hkit-cli/src/mutation.rs` (move the inline `mod tests` to the new file), new `crates/hkit-cli/src/mutation_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-4 | `crates/hkit-cli/src/stop_quality_tests.rs`, new `.cargo/mutants.toml`, `templates/validator_rubric.md` (Gate 2 line only) | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

T01 and T02 are disjoint and can run in parallel.

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file ≤ 750 lines. Coordinator, after both merge: `hkit verify --tier3` on the T01 worktree diff reports its survivors, and the AC-4 `cargo mutants` check reports 0 missed.

## 7. Outcome

(pending)
