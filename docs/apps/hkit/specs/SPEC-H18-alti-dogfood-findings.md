---
type: Spec
id: SPEC-H18
title: alti Dogfood Findings (Bronze Read-Only Git and Project Slop Budget)
description: "Read-only git forms on Bronze that the hook denied during the alti dogfood (`worktree list` with a redirect, `branch` listing, `remote -v`, `config --get`, `count-objects`) are allowed; the PR judge and the curate digest read the project's `slop_budget` from `harness.yaml` instead of hkit's own 750/80/0 constants, with a new `max_suppressions` ceiling."
rag_index: false
tags: [spec, hooks, bronze, judge, slop-budget, dogfood]
related:
  - docs/specs/SPEC-H17-agy-post-contract-and-harness-hygiene.md
  - crates/hkit-core/src/bronze.rs
  - crates/hkit-core/src/config.rs
  - crates/hkit-cli/src/curate.rs
  - data-ml/src/hkit_data/judge.py
  - schemas/harness_config.schema.json
updated: 2026-11-27T05:00:00Z
horizon: V1
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`evaluate_pre_tool_use` allows, on a protected repo, `git -C <p> worktree list 2>&1`, `worktree list 2>/dev/null`, `worktree list --porcelain > /tmp/x`, `worktree list 2> /dev/null`, `branch`, `branch --list`, `branch -a`, `branch -r -v`, `branch --show-current`, `branch --list 'spec-*'`, `remote`, `remote -v`, `remote get-url origin`, `config --get remote.origin.url`, `config --get-all x`, `config --list`, `config --get --type=bool core.bare`, `count-objects -v`; and still denies with `HG-BRONZE-READONLY` `branch foo`, `branch -D foo`, `branch -m a b`, `branch -c a b`, `branch -a foo`, `branch --set-upstream-to=x`, `branch --edit-description`, `remote add x y`, `remote remove x`, `remote set-url x y`, `remote prune x`, `config user.name x`, `config --unset x`, `config --unse x`, `config --get x --add y`, `config --list --file=/tmp/x`, `config --list -zf /tmp/x`, `config --get x -f/tmp/y`, `worktree list > <p>/x`, `fetch`, `gc`."
  AC-2: "`hkit-judge pr` scores the `slop_and_budget_discipline` pillar 100 when the slop baseline is within the project's `harness.yaml` `slop_budget` (`max_file_lines`, `claude_md_max_lines`, new `max_suppressions`, defaults 750/80/0) and 0 otherwise; with `--base <sha>` the budget is read from `<sha>:harness.yaml`, so a PR cannot raise its own budget; with no `harness.yaml` the defaults apply and today's scores are unchanged."
  AC-3: "`slop_budget.max_suppressions` (integer, 0..=10000, default 0) is accepted by `hkit-core` config parsing and by `schemas/harness_config.schema.json` (10000 accepted, 10001 and -1 rejected by both, omitted = 0); `hkit curate --digest` de-slop actions use the project's `max_file_lines`, `claude_md_max_lines` and `max_suppressions` instead of 750/80/0."
---

# SPEC-H18 — alti Dogfood Findings (Bronze Read-Only Git and Project Slop Budget)

> **Baseline:** `EduardoShibukawa/spec-h17` @ `80067f8` (PR #14, not merged yet; this branch stacks on it because it changes `bronze.rs` after SPEC-H17). **Horizon:** V1. **Review (Gemini):** r1 `ctx_3ffad8fcf0c2` WARN, 0 P0, 3 P1 (`config` ban list must match `=`, attached `-f`, short clusters and long prefixes; `bronze_git.rs` wiring via `#[path]`; `max_suppressions` bounds tests in `config.rs` and the schema), 5 P2 (bool/non-dict YAML guards and `ENABLED_CONFIG` in the base commit, suppression action text, more AC-1 rows, `cargo fmt` in the checks, drop a duplicate test and keep `remote` inline); report `.storage/handoff/spec-h18-review-r1.md`, all applied. All narrow, so execution starts without an r2 (memory `spec-review-loop-cap`). **Source:** owner's "Corrigir os achados" for the post-H17 alti dogfood (2026-11-27), worktree `alti/dogfood-h17` @ `a27fd30` (alti `main`, PR #40 merged).

## 0. Dogfood result (what was run, what was found)

Installed `hkit` (built from `80067f8`), read-only on alti code:

| Check | Result |
|---|---|
| `hkit doctor --repo <wt>` | `ok`; `harness.yaml` valid; packs rust/python/typescript valid |
| `hkit verify --layer all --repo <wt>` | PASS, 30 tests (ruff, 4 contract tests, `tsc`) |
| `hkit verify --diff --ratchet --repo <wt>` | PASS |
| alti `mise run lint` / `typecheck` / `fmt` / `test` / `test-all` | all exit 0; `test` 1296 passed, `test-all` 2096 passed, 4 skipped |
| `hkit-judge pr --base a27fd30^1` (PR #40) | WARN, 55.0, grade C: `SLOP-BUDGET` FAIL "max_file_lines=1085, suppression_count=31" |
| `hkit curate --repo <wt>` | 5 file-size hotspots (4 test files 1161-1891 lines, `harness/scripts/ui_smoke.py` 1085) |
| Bronze pre-hook probe (28 git forms, `.storage/handoff/probe-h18.sh`) | 8 expected denials ok; 6 false denials (section 1.1) |

No alti code finding breaks an alti gate: alti declares `slop_budget.max_file_lines: 2000` and every file is under it, and the 31 suppressions are documented `# noqa: BLE001` (tracing must never fail a request), `# type: ignore[import-not-found]` (optional `langfuse`), lazy `# noqa: PLC0415` imports and `# noqa: E402` after a `sys.path` bootstrap. The judge's C comes from hkit applying its own constants, so both findings are hkit findings; there is no alti spec this round.

## 1. Problem

1. **Bronze false denials.** `check_read_only_git` (`bronze.rs:170`) checks `rest`, every token after the subcommand, including redirect tokens. `git_worktree_allowed` accepts `list` only when every remaining token is `--porcelain`, so `worktree list 2>&1 | head` and `worktree list 2>/dev/null` are denied (the first one hit the coordinator at the start of this dogfood), while `log ... 2>&1` passes because `log` ignores its args. Redirect targets are already checked earlier in `check_protected_shell_mutation` (a redirect into a protected path is denied before `check_read_only_git` runs). Read-only `branch` listing, `remote` listing, `config` reads and `count-objects` fall into `_ => false`.
2. **Judge ignores the project budget.** `judge.py` `_slop_budget` passes only when `max_file_lines <= 750`, `suppression_count == 0` and `claude_md_lines <= 80` (module constants `MAX_FILE_LINES`, `MAX_CLAUDE_MD_LINES`). These are hkit's own CONVENTIONS, not alti's: `hkit verify --ratchet` already uses the project's `slop_budget` (`verify.rs` `check_slop_ratchet`). Every PR in a repo with a different budget scores the same C, so the pillar carries no signal. `curate.rs` `de_slop_actions` has the same constants (`> 80`, `> 0`, `SlopBudget::default().max_file_lines`).
3. **No suppression ceiling.** `SlopBudget` has no field for suppressions, so a project cannot state an accepted count; the judge's zero is the only rule.

## 2. Target Behavior

### 2.1 Read-only git on Bronze (AC-1, `bronze.rs`)

- In `check_read_only_git`, build `rest` without redirect tokens: skip a token when `unquoted_redirect(token)` is `Some((op, target))`, and also skip the next token when `target` is empty (`2> /dev/null`). Quoted redirect-looking text stays an argument (it is not a redirect).
- New arms in the `allowed` match:
  - `"count-objects" => true`.
  - `"branch" => git_branch_list_only(&rest)`: true when every arg is one of `--list`, `-l`, `-a`, `--all`, `-r`, `--remotes`, `-v`, `-vv`, `--verbose`, `--show-current`, `--no-color`, or `--format=<x>`; positional args (patterns) are allowed only if `--list` or `-l` is present. No args is true.
  - `"remote"` (inline in the match, no helper): true for no args, all args in `-v` / `--verbose`, or `get-url` followed by only `--all`/`--push` flags and one name.
  - `"config" => git_config_read_only(&rest)`: skip any number of leading `--local`, `--show-origin`, `--null`, `-z`; the next arg must be `--get`, `--get-all`, `--get-regexp`, `--list` or `-l`; and no arg may be (a) a banned long option per the existing `is_banned_long_option(arg, &["add", "append", "unset", "unset-all", "replace-all", "rename-section", "remove-section", "edit", "file", "blob", "global", "system", "worktree"])` (it already handles `--name=value` and unambiguous prefixes such as `--unse`), or (b) a single-dash cluster (`-x...`, not `--`) containing `e` or `f` (`-e`, `-f`, `-f/tmp/y`, `-zf`). `--type=<t>` and other read flags pass.
- Everything else keeps `_ => false`.
- Layout: `bronze.rs` is 673 lines, too close to 750 for this change. Move `is_banned_long_option`, `git_worktree_allowed`, `check_read_only_git` and the new helpers into a new `crates/hkit-core/src/bronze_git.rs`, declared inside `bronze.rs` as `#[path = "bronze_git.rs"] mod bronze_git;` (the same pattern as `bronze_tests.rs` at the end of `bronze.rs`) and called as `bronze_git::check_read_only_git`; `lib.rs` does not change.

### 2.2 Project slop budget in the judge (AC-2, `judge.py`)

- `_slop_budget(repo, base)` reads `slop_budget` from `harness.yaml`: `git show <base>:harness.yaml` when `base` is set (same pattern as `load_config` for `.hkit/judge.yaml`), else `repo / "harness.yaml"`. Missing file, missing key or unreadable YAML -> defaults `max_file_lines=750`, `claude_md_max_lines=80`, `max_suppressions=0` (today's constants, kept as the defaults). A present but non-integer value -> that field's default (the Rust config is the validator; the judge stays advisory). Guards: the YAML root and `slop_budget` must be `dict`, and a value counts only when `isinstance(v, int) and not isinstance(v, bool)`.
- Pass when `max_file_lines <= budget.max_file_lines`, `suppression_count <= budget.max_suppressions` and `claude_md_lines <= budget.claude_md_max_lines`. Notes name the budget: `baseline max_file_lines=1085/2000, suppression_count=31/31, claude_md_lines=78/80` (and `budget drift: ...` with the same numbers on fail).

### 2.3 `max_suppressions` and the curate digest (AC-3)

- `config.rs` `SlopBudget`: `#[serde(default)] pub max_suppressions: u32` (default 0, `Default` impl updated); validation `0..=10000` next to the existing `claude_md_max_lines` check. `schemas/harness_config.schema.json` `slop_budget.properties.max_suppressions`: `{"type": "integer", "minimum": 0, "maximum": 10000}`.
- `curate.rs` `de_slop_actions(metrics, budget)`: thresholds from the project's `SlopBudget` (loaded with `crate::config::load_harness_config`, default on error); the action texts name the budget numbers (e.g. `Reduce suppressions from {} to <= {}; fix root causes.`). `verify.rs` `check_slop_ratchet` does not change (it ratchets against the baseline, not the ceiling).

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/bronze.rs` (2.1), `crates/hkit-core/src/bronze_git.rs` (new, 2.1 layout), `crates/hkit-core/src/bronze_tests.rs` (one table test preceded by `// SPEC-H18:AC-1` calling `crate::evaluate_pre_tool_use` with Bash inputs on a protected repo built as the existing Bronze tests build it: every allowed and denied form listed in AC-1; existing tests unchanged and passing) | AC-1 | — | `cargo fmt --all -- --check && cargo test -p hkit-core bronze && cargo test -p hkit-core shell_policy && cargo clippy -p hkit-core --all-targets -- -D warnings`; formatted files <= 750 |
| **T02** | `crates/hkit-core/src/config.rs`, `schemas/harness_config.schema.json`, `crates/hkit-cli/src/curate.rs` (2.3), `data-ml/src/hkit_data/judge.py` (2.2), `data-ml/tests/test_judge.py` (tests preceded by `# SPEC-H18:AC-2`: baseline 1085/31/78 with `harness.yaml` `slop_budget: {max_file_lines: 2000, max_suppressions: 31}` -> pillar 100; same with `max_suppressions: 30` -> 0; `--base` commit holding `ENABLED_CONFIG` in `.hkit/judge.yaml` and a 750 budget, with a HEAD `harness.yaml` raising it to 2000 -> 0 (the existing tests already cover the no-`harness.yaml` case); `max_file_lines: true` -> default 750; and `# SPEC-H18:AC-3`: `max_suppressions` 31 and 10000 validate against `harness_config.schema.json`, -1 and 10001 do not). Rust: `config.rs` tests next to the existing `slop_budget` assertions (10000 parses, 10001 and -1 fail closed, omitted = 0) and one `de_slop_actions` unit test in `curate.rs`'s test module (neither counted for AC citations) | AC-2, AC-3 | — | `cargo fmt --all -- --check && cargo test -p hkit-core config && cargo test -p hkit-cli curate && cargo clippy --workspace --all-targets -- -D warnings && cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q tests/test_judge.py` |
| **T03** | Coordinator: `docs/tasks/SPEC-H18/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; section 5 | — | T01, T02 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `bronze.rs` 673 (about 500 after the move), `bronze_tests.rs` 535, `config.rs` 683, `curate.rs` 304, `judge.py` 487, `test_judge.py` 276. T01 and T02 share no file.

## 4. Non-Goals

- No new alti spec: no alti gate fails (section 0). Declaring `max_suppressions: 31` in alti's `harness.yaml` is an alti change for the owner to decide after this merges.
- No change to `curate`'s Laya route advice (cold start, `sample_size < 200`, always recommends `frontier_reasoner` while the top-level `recommended_pool` says `bulk_coder`); noted for the owner, not a dogfood false denial.
- No `git branch`/`remote`/`config` write forms on Bronze, no `remote show` (it contacts the network), no `config` new-style subcommands (`git config get`).
- No change to `hkit verify --ratchet`, the hotspot list or file-size metrics.

## 5. Verification (T03)

With the reinstalled `hkit`: (1) `.storage/handoff/probe-h18.sh` gives 0 false denials and the same 8 denials; `probe-h10.sh`, `probe-h11.sh`, `probe-h17.sh` unchanged; (2) `hkit-judge pr --repo <alti wt> --base a27fd30^1` still gives 55/C (alti declares no `max_suppressions`), and in a scratch git repo holding alti's `harness.yaml` plus `max_suppressions: 31` and alti's `.storage/slop-baseline.json` (nothing written to the alti worktree), the pillar is 100; (3) `hkit doctor --repo <alti wt>` still `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 | `cent-ai/deepseek-v4.1-flash-free` (owner, 2026-11-27) |
| 2 | T03 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_40aeec91ac3c`, `75b248a`): as specified; new `bronze_git.rs` (198 lines) declared with `#[path]` inside `bronze.rs` (673 -> 573 lines), one AC-1 table test in `bronze_tests.rs`. Probed with the worker's debug `hkit`: `probe-h10.sh`, `probe-h11.sh`, `probe-h17.sh` byte-identical to the installed `hkit`; `probe-h18.sh` 28/28 as expected (0 false denials, the 8 denials kept); an adversarial scratch probe (`config --file=`, `-f`, `--fi=`, `-e`, `--global`, `branch --list -D`, `remote -v add`, redirects into Bronze) is all denied.
- T02 (`ctx_317bb50b60de`, `e9ad0c7`): as specified; `judge.py` `project_slop_budget(repo, base)` reads `<base>:harness.yaml` (defaults 750/80/0), `curate.rs` `de_slop_actions(metrics, budget)`, `SlopBudget.max_suppressions` (0..=10000) in `config.rs` and the schema.
- Both worktrees were removed with one literal `orca worktree rm --worktree path:<p>` each.
- T03: `hkit` rebuilt from `85f1dec` and reinstalled; section 5 passes with it, compared against a scratch release build of `80067f8`: (1) `probe-h10.sh`, `probe-h11.sh`, `probe-h17.sh` byte-identical; `probe-h18.sh` goes from 7 `FALSE-DENY` (section 0 counted 6; the `2>&1 | head` form is the seventh) to 0, the 8 denials unchanged; (2) `hkit-judge pr --repo <alti wt> --base 69548106ea69` still WARN 55.0/C (`suppression_count=31/0`); a scratch repo with alti's `harness.yaml` plus `max_suppressions: 31` and alti's slop baseline scores the pillar 100 (`31/31`), with and without `--base`, and 0 with `max_suppressions: 30`; nothing was written to the alti worktree; (3) `hkit doctor --repo <alti wt>` `ok`. `mise run test-all` (data-ml 357 passed), `mise run ci-gate` and `hkit verify --layer contract` pass.
