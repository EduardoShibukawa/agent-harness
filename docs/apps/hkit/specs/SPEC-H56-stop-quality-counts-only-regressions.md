---
type: Spec
id: SPEC-H56
title: Stop-Time Code Quality Counts Only Regressions Against HEAD
description: "The SPEC-H53 stop check runs the absolute quality_findings on every uncommitted changed file, so any edit to a file with old debt (hook_state.rs nesting 7) or with the `#[cfg(test)] #[allow(...)] mod tests;` wiring denies the stop. Compare each changed file with its HEAD blob and deny only on regressions, and stop counting `#[allow(` attributes in `#[cfg(test)]` attribute runs as suppressions."
rag_index: false
tags: [spec, stop-gate, code-quality, ratchet, regression]
related:
  - docs/specs/SPEC-H53-code-quality-at-stop.md
  - docs/specs/SPEC-H55-tier3-mutation-in-merge-gate.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3]
---

# SPEC-H56 — Stop Code Quality Counts Only Regressions

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` after SPEC-H55 merges. **Source:** session 6, SPEC-H55 T02 worker (`ctx_9e07a00afb6d`): after a one-character edit to `stop_quality.rs:49` the stop hook denied with `HG-STOP-CODE-QUALITY` "2 suppressions (budget <= 0)" and the worker started editing out-of-scope code to satisfy it. **Owner decision:** 2026-12-08 (session 6): fix by spec, no temporary mitigation. **Review:** Antigravity `.storage/handoff/spec-h56-review.md` (T01 PASS-with-fixes, T02 FAIL); F1–F9 applied, F5 resolved with option A (HEAD), F6 accepted as a known limit.

## 1. Context — evidence

1. `stop_quality.rs` `with_code_quality` runs `post_quality::quality_findings(rel_path, src, budget)` on the full current text of each uncommitted changed file (`collect_changed_files_z`, `git status --porcelain -z`). `quality_findings` (`post_quality.rs:121-164`) is absolute: function lines > 45, nesting > 4, suppressions > `slop_budget.max_suppressions` (default `0`, `config.rs:71`), any intra-file duplicate 5-line block.
2. Suppressions are every line containing `# noqa`, `# type: ignore`, `@ts-expect-error` or `#[allow(` (`post_quality.rs:127-134`). The test wiring `#[cfg(test)] #[allow(clippy::unwrap_used, ...)] #[path = "x_tests.rs"] mod tests;`, used by `#![deny(clippy::unwrap_used)]` modules with external test files (`stop_quality.rs:214-222`, `post_quality.rs:380-383`, SPEC-H55's `mutation.rs`), counts as a suppression, so budget `0` is exceeded by the wiring itself.
3. Old debt denies unrelated edits: a one-line change to a file that already has nesting 7 (`hook_state.rs`) denies the stop, and the worker is pushed to refactor code outside its slice. The stop-gate cap lets it through only after two wasted turns.
4. In LiveBench task repos (fresh files) the absolute check and a regression check give the same answer: a new file has no HEAD blob.
5. On the coordinator's long-lived branch `branch.<name>.base` is `origin/main`, 65 commits back, where `post_quality.rs` and `stop_quality.rs` do not exist; a `diff_base` comparison would treat them as new. The stop check only looks at uncommitted files, so `HEAD` is the matching base.

## 2. Design Gate (deepest-module plan)

1. Test-item attributes are not suppressions (`post_quality.rs`): extract a pure `pub(crate) fn count_suppressions(src: &str) -> u32`. Group consecutive outer-attribute lines (trimmed line starts with `#[`), flushing the run on any non-`#[` line and at EOF. A run is test-only iff one of its lines, after removing a trailing `//` comment and trimming, equals `#[cfg(test)]` (exact match: never a substring of a comment, never `#[cfg(not(test))]`). When a run flushes, its `#[allow(` lines count iff the run is not test-only. The markers `# noqa`, `# type: ignore`, `@ts-expect-error` always count, on any line. Keep a single `"#[allow("` literal in `post_quality.rs` (the file must not raise its own count).
2. Regression floor (`post_quality.rs`): new `pub(crate) fn quality_regressions(rel_path: &str, src: &str, base_src: Option<&str>, budget: &SlopBudget) -> Vec<(&'static str, String)>`. With `None` it is today's absolute check. With `Some(base)` each limit rises to the base's own value: function lines only when `cur.max_function_lines > max(45, base.max_function_lines)`; nesting only when `cur > max(4, base)`; suppressions only when `count_suppressions(cur) > max(budget.max_suppressions, count_suppressions(base))`; duplicate blocks only when the current file has one and the base had none. Same rule ids and issue texts. `quality_findings(rel_path, src, budget)` becomes the one-line delegation `quality_regressions(rel_path, src, None, budget)`, so the PostToolUse hint (`post_quality.rs:191`) keeps its behaviour apart from item 1.
3. Base text (`stop_quality.rs`): extract `fn read_base_file(repo: &Path, rel_path: &str) -> Option<String>` that runs `git cat-file blob --end-of-options HEAD:<rel_path>` with `std::process::Command` in `repo` (stdout only, stderr ignored; do not use `run_cmd_in` or `git show`, which merge stderr, follow textconv, and print trees). It returns `Some(s)` only when the exit status is success and `String::from_utf8(stdout)` is `Ok`; otherwise `None` (new or untracked file, tree/submodule, non-UTF-8 blob, unborn HEAD). `with_code_quality` calls `quality_regressions(.., read_base_file(..), ..)` instead of `quality_findings`, and stays ≤ 96 lines. ruff is unchanged.
4. Known limits, accepted: per-file maxima hide a new long function or deep block in a file that already has a worse one; a file whose HEAD already has a duplicate block can add another (the check is boolean); a renamed file (`R` in porcelain) has no blob at `HEAD:<new path>` and is checked as new; commits are not re-checked (the stop check sees uncommitted files only, as in SPEC-H53). `verify --ratchet` stays the precise ratchet.

## 3. Acceptance Criteria

- **AC-1 (test attributes).** `// SPEC-H56:AC-1` in `crates/hkit-cli/src/post_quality_tests.rs`: `count_suppressions` gives `0` for `"#[cfg(test)]\n#[allow(clippy::unwrap_used)]\n#[path = \"x_tests.rs\"]\nmod tests;\n"` and for `"#[allow(clippy::unwrap_used)]\n#[cfg(test)]\nmod tests;\n"`; gives `1` for `"#[allow(dead_code)]\nfn f() {}\n"`, `"#[allow(dead_code)]"` (EOF flush), `"x = 1  # noqa\n"`, `"#[allow(dead_code)] // #[cfg(test)]\nfn f() {}\n"`, `"#[cfg(not(test))]\n#[allow(dead_code)]\nfn f() {}\n"`, and `"#[cfg(test)]\nmod tests;\n#[allow(dead_code)]\nfn prod() {}\n"`.
- **AC-2 (regression floor).** `// SPEC-H56:AC-2` in `post_quality_tests.rs`:
  - base with a 60-line function and nesting 6: one added line elsewhere (same maxima) gives no findings; the function grown to 61 lines gives `HG-RATCHET-FUNCTION-LINES`; nesting deepened to 7 gives `HG-RATCHET-NESTING`; `base_src = None` with the 60-line function equals `quality_findings`.
  - clean base (10-line function, nesting 1): growing to 12 lines and nesting 2 gives no findings.
  - suppressions: base with one `#[allow(dead_code)]` (budget 0) and current with one gives none, current with two gives `HG-RATCHET-SUPPRESSIONS`; base with zero and current with one under `max_suppressions = 2` gives none.
  - duplicates: a 5-line duplicate in both base and current gives none; a clean base whose current adds one gives `HG-RATCHET-DUPLICATE-BLOCKS`.
- **AC-3 (stop uses HEAD).** `// SPEC-H56:AC-3` in `crates/hkit-cli/src/stop_quality_tests.rs`: temp git repo, `features: {code_quality: deny, completion_proof: off}`, committed `app.py` with a 50-line function; an uncommitted one-line edit elsewhere in `app.py` gives `raw` unchanged; growing that function to 52 lines gives `HG-STOP-CODE-QUALITY`; a new untracked `new.py` with a 50-line function gives `HG-STOP-CODE-QUALITY` naming `new.py`; `read_base_file` on a directory path (`HEAD:<dir>`) is `None`. Hermetic `PATH` (temp bin dir with only a symlinked `git`), restored by an RAII guard under `ENV_LOCK` (like `EnvOff` in `stop_quality_cap_tests.rs`).
- **Existing H53 AC-3 tests stay real regressions:** `stop_quality_cap_tests.rs` `git_repo_flat` commits a clean 2-line `app.py` and writes the 50-line `giant()` as the uncommitted edit, so its shadow, deny and cap tests still see a new long function.

## 4. Non-Goals

- No change to `verify --ratchet`, `core::verify` suppression ratchet, packs, `parse_porcelain_z`, the stop-gate cap or `end_gate`.
- The PostToolUse hint call (`post_quality.rs:191`) stays absolute (no git spawn on the hot edit path). If hints on old-debt files still distract workers, a follow-up can compare with HEAD only when `quality_findings` is non-empty.
- No per-function diffing; no ruff baseline.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/post_quality.rs` (`count_suppressions`, `quality_regressions`, `quality_findings` delegation), `crates/hkit-cli/src/post_quality_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-3 | `crates/hkit-cli/src/stop_quality.rs` (`read_base_file` + call swap), `crates/hkit-cli/src/stop_quality_tests.rs`, `crates/hkit-cli/src/stop_quality_cap_tests.rs` (`git_repo_flat` only) | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

T02 after T01 (it calls `quality_regressions`).

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file ≤ 750 lines. Coordinator: `hkit verify --diff --tier3` in each worker worktree before merge (SPEC-H55 Gate 2), plus hand-made mutants for statement deletion in `count_suppressions` (the run flush) and in `read_base_file` (the UTF-8 / status check).

## 7. Outcome

Merged 2026-12-08 (session 6): T01 `9e36a0c` (`count_suppressions` per attribute run, `quality_regressions`, `quality_findings` delegation) + `d99840e` (EOF flush simplified; killed the one tier3 survivor `in_run && !..` → `||`); T02 `324741f` (`read_base_file` via `git cat-file blob HEAD:<path>`, stdout only; `with_code_quality` uses `quality_regressions`; `git_repo_flat` commits a clean file and leaves the long function as the edit). Coordinator gate per SPEC-H55: tier3 on T01 slice 36 caught / 1 missed (fixed), on T02 slice 4 caught / 0 missed; the status-check deletion in `read_base_file` is killed by the directory → `None` test. 466 hkit-cli tests green.
