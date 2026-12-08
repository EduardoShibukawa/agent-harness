---
type: Spec
id: SPEC-H56
title: Stop-Time Code Quality Counts Only Regressions Against the Worktree Base
description: "The SPEC-H53 stop check runs the absolute quality_findings on every changed file, so any edit to a file with old debt (hook_state.rs nesting 7) or with the repo's standard `#[cfg(test)] #[allow(...)] mod tests;` declaration denies the stop. Compare each changed file with its version at the worktree base and deny only on regressions, and stop counting `#[allow(` attributes on `#[cfg(test)]` items as suppressions."
rag_index: false
tags: [spec, stop-gate, code-quality, ratchet, regression]
related:
  - docs/specs/SPEC-H53-code-quality-at-stop.md
  - docs/specs/SPEC-H50-diff-base-follows-worktree.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: draft
acs: [AC-1, AC-2, AC-3]
---

# SPEC-H56 — Stop Code Quality Counts Only Regressions

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` after SPEC-H55 merges. **Source:** session 6, SPEC-H55 T02 worker (`ctx_9e07a00afb6d`): after a one-character edit to `stop_quality.rs:49` the stop hook denied with `HG-STOP-CODE-QUALITY` "2 suppressions (budget <= 0)" and the worker started editing out-of-scope code to satisfy it. **Owner decision:** 2026-12-08 (session 6): fix by spec, no temporary mitigation; the stop-gate cap bounds the damage meanwhile.

## 1. Context — evidence

1. `stop_quality.rs` `with_code_quality` runs `post_quality::quality_findings(rel_path, src, budget)` on the full current text of each changed file. `quality_findings` (`post_quality.rs:121-160`) is absolute: function lines > 45, nesting > 4, suppressions > `slop_budget.max_suppressions` (default `0`, `config.rs:71`), any intra-file duplicate 5-line block.
2. Suppressions are every line containing `# noqa`, `# type: ignore`, `@ts-expect-error` or `#[allow(` (`post_quality.rs:127-134`). The repo's standard test wiring `#[cfg(test)] #[allow(clippy::unwrap_used, ...)] #[path = "x_tests.rs"] mod tests;` (`stop_quality.rs`, `post_quality.rs:381`, and most `hkit-cli` modules) counts as a suppression, so budget `0` is exceeded by the convention itself.
3. Old debt denies unrelated edits: a one-line change to a file that already has nesting 7 (`hook_state.rs`, as the PostToolUse hint reports) denies the stop, and the worker is pushed to refactor code outside its slice. The stop-gate cap (2 denies per tree, then allow) lets it through only after two wasted turns.
4. In LiveBench task repos (fresh files) the absolute check and a regression check give the same answer: a new file has no base version.
5. `verify_rules::diff_base(repo)` (SPEC-H50) resolves the worktree base OID (`branch.<name>.base`, then `main`, then `origin/main`).

## 2. Design Gate (deepest-module plan)

1. Test-item attributes are not suppressions (`post_quality.rs`): extract a pure `pub(crate) fn count_suppressions(src: &str) -> u32` used by `quality_findings`. In a run of consecutive attribute lines (trimmed line starts with `#[`), if the run contains `#[cfg(test)]`, its `#[allow(` lines are not counted. Every other marker line counts as today. The PostToolUse hint gets this for free.
2. Regression floor (`post_quality.rs`): `quality_findings` gains a sibling `pub(crate) fn quality_regressions(rel_path: &str, src: &str, base_src: Option<&str>, budget: &SlopBudget) -> Vec<(&'static str, String)>`. With `base_src = None` (new or untracked file) it equals `quality_findings`. With `Some(base)`, each limit is raised to the base's own value: function lines reported only when `cur.max_function_lines > max(45, base.max_function_lines)`; nesting only when `cur > max(4, base)`; suppressions only when `count_suppressions(cur) > max(budget.max_suppressions, count_suppressions(base))`; duplicate blocks only when the current file has one and the base had none. Same rule ids and issue texts as `quality_findings`. `quality_findings` itself keeps its signature and behaviour (apart from item 1), so the PostToolUse hint does not change.
3. Base text (`stop_quality.rs`): `with_code_quality` resolves `base = verify_rules::diff_base(repo)` once (fallback `HEAD`) and, per kept file, reads `git show <base>:<rel_path>` (`--end-of-options` style argument hygiene as in `verify_rules.rs`); a failed `show` (file new since base) gives `None`. It then calls `quality_regressions` instead of `quality_findings`. ruff is unchanged (it reports the current file; ruff regressions are out of scope).
4. Known limit, accepted: a per-file maximum hides a new long function in a file that already has a longer one. The `verify --ratchet` gate stays the precise ratchet.

## 3. Acceptance Criteria

- **AC-1 (test attributes).** `// SPEC-H56:AC-1` in a new `crates/hkit-cli/src/post_quality_regression_tests.rs`: `count_suppressions` gives `0` for `"#[cfg(test)]\n#[allow(clippy::unwrap_used)]\n#[path = \"x_tests.rs\"]\nmod tests;\n"`, `1` for `"#[allow(dead_code)]\nfn f() {}\n"`, `1` for `"x = 1  # noqa\n"`, and `1` for a `#[cfg(test)]` run followed by a blank line and then a separate `#[allow(dead_code)]` item.
- **AC-2 (regression floor).** `// SPEC-H56:AC-2` in the same file: with a base holding a 60-line function and nesting 6, a current text that adds one line elsewhere (same maxima) gives no findings; a current text whose function grows to 61 lines gives `HG-RATCHET-FUNCTION-LINES`; `base_src = None` with the 60-line function gives the same findings as `quality_findings`; a current text that adds one `#[allow(dead_code)]` outside any `#[cfg(test)]` run to a base that had none gives `HG-RATCHET-SUPPRESSIONS`; a duplicate block present in both base and current gives none.
- **AC-3 (stop uses the base).** `// SPEC-H56:AC-3` in a new `crates/hkit-cli/src/stop_quality_base_tests.rs` (wired from `stop_quality.rs` like `cap_tests`): temp git repo, `features: {code_quality: deny, completion_proof: off}`, committed `app.py` with a 50-line function; an uncommitted one-line edit elsewhere in `app.py` gives `raw` unchanged; growing that function to 52 lines gives `HG-STOP-CODE-QUALITY`; a new untracked `new.py` with a 50-line function gives `HG-STOP-CODE-QUALITY` naming `new.py`. Hermetic `PATH` without ruff (copy the existing pattern), `ENV_LOCK` once.

## 4. Non-Goals

- No change to `verify --ratchet`, `core::verify` suppression ratchet, packs, or the PostToolUse hint call (`post_quality.rs:191`).
- No per-function diffing; no ruff baseline.
- No change to the stop-gate cap or to `end_gate`.

## 5. Tasks

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/post_quality.rs` (`count_suppressions`, `quality_regressions`, test-module wiring), new `crates/hkit-cli/src/post_quality_regression_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |
| T02 | AC-3 | `crates/hkit-cli/src/stop_quality.rs` (base text + call swap), new `crates/hkit-cli/src/stop_quality_base_tests.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

T02 after T01.

## 6. Verification (fail-closed)

`timeout 900 cargo fmt --all -- --check && timeout 900 cargo clippy --workspace --all-targets -- -D warnings && timeout 900 cargo test -q`; every touched non-test file ≤ 750 lines. Coordinator: `hkit verify --diff --tier3` in each worker worktree before merge (SPEC-H55 Gate 2), plus hand-made mutants for statement deletion in `count_suppressions` (the `#[cfg(test)]` run reset).

## 7. Outcome

(pending)
