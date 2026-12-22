---
type: Spec
id: SPEC-H15
title: Clean Test Telemetry, Kept Worker Events, Commit-Proof Receipts
description: "Three dogfood findings: tests stop writing hook events and spans into the real repo, a worktree removal first copies the worker's hook events into the parent, and the receipt's tree hash binds content so a verified commit no longer goes stale at Stop."
rag_index: false
tags: [spec, hooks, telemetry, receipts, worktrees]
related:
  - docs/specs/SPEC-H09-bronze-reads-and-staged-commits.md
  - docs/specs/SPEC-H14-context-budget-advisory.md
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-cli/src/tool_spans.rs
updated: 2026-11-27T02:00:00Z
horizon: V1
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs:
  AC-1: "Tests do not write telemetry into the repo they run from: under `cargo test` the variables `HKIT_OTEL_JSONL`, `TRACEPARENT` and `TRACESTATE` are empty even when the calling agent session sets them (`.cargo/config.toml` `[env]` with `force = true`), and the data-ml live-hook test runs `hkit hook pre` with `--repo <tmp_path>`, `cwd=<tmp_path>` and those three variables removed, so its deny event lands in `<tmp_path>/.storage/harness/hook_events.jsonl` and the repo's own `.storage/harness/hook_events.jsonl` keeps its size."
  AC-2: "`worktree_removal_paths(cmd)` returns, for each `&&`/`||`/`;`/`|` segment of `cmd`, the path of `orca worktree rm` with `--worktree path:<p>` or `--worktree=path:<p>` (any other selector yields nothing) and of `git worktree remove [-f|--force]... <p>`; quoted paths are unquoted; anything else yields an empty list."
  AC-3: "On an allowed PreToolUse whose command removes a worktree `<p>` (AC-2), when `<p>/.storage/harness/hook_events.jsonl` is a regular file and `<p>` is not the hook's repo root, hkit copies it to `<root>/.storage/harness/worker_events/<file name of p>.jsonl` (overwriting) before the tool runs; a relative `<p>` resolves against `<root>`; a denied command, a missing source or any I/O error copies nothing; the decision and exit code are those without the copy."
  AC-4: "`compute_working_tree_hash` depends only on the content git would commit with `git add -A`: it is equal before and after `git add <paths>`, equal before and after `git commit` of the staged changes (with unrelated untracked files present), and differs after a content change, a deletion or a new untracked non-ignored file; it writes no git object. After `git add a && hkit verify --diff && git commit` in a repo that still has an untracked file, the scoped Stop gate returns `HG-STOP-OK`."
---

# SPEC-H15 — Clean Test Telemetry, Kept Worker Events, Commit-Proof Receipts

> **Baseline:** `main` @ `cde1693` (SPEC-H14 merged). **Horizon:** V1. **Source:** the SPEC-H14 window dogfood (2026-11-26), three findings recorded in `.storage/handoff/HANDOFF.md`. **Review (Gemini):** r1 `ctx_21e52b2bc6b8` FAIL, 1 P0 (`run_tests.rs` leaves `TRACEPARENT` set, so the AC-1 env test flakes in the full run), 2 P1 (`symlink_metadata`; never parse failed git output), 3 P2 (executable bit vs Non-Goals; `--`/`git -C` and the `receipt_cmd` move; drop the T03 fallback); report `.storage/handoff/spec-h15-review-r1.md`, all applied. The P0 was narrow, so execution started without an r2 (memory `spec-review-loop-cap`).

## 1. Problems (measured)

1. **Test telemetry in the real repo.** The repo's `.storage/harness/hook_events.jsonl` has 347 events with `host: auto` on 2026-11-26, 141 of them `HG-NO-VERIFY-BYPASS` denials with `payload_preview: null`. Their source is `data-ml/tests/test_medallion.py::test_evidence_receipt_contract_and_live_hkit_hooks`, which runs `target/release/hkit hook pre --cmd "git commit -n -m x"` with no `--repo`, so the hook walks up from `data-ml/` to the repo's `harness.yaml` and records there (the handoff blamed `cargo test`; it is pytest). The same events carry the coordinator's trace id, because tests inherit `TRACEPARENT`. Under `hkit run wrap` the agent's env also has a relative `HKIT_OTEL_JSONL=.storage/harness/runs/wrap_<session>/`, so hook-driving tests write `trace.otlp.json` relative to their cwd: stray `.storage/` trees exist in `crates/hkit-cli/`, `data-ml/` and `data-ml/src/hkit_data/`.
2. **Worker events lost.** A worker's hooks write into its child worktree's `.storage/harness/hook_events.jsonl`; `orca worktree rm` deletes it. The last window saved four files to `.storage/handoff/worker-events/` by hand.
3. **Stale receipt after a verified commit.** `compute_working_tree_hash` (`hook_state.rs`) hashes `HEAD` + `git status --porcelain` + `git diff HEAD` + untracked files. `git commit` changes `HEAD` and the status, so a receipt made by `git add && hkit verify --diff && git commit` no longer matches. When the tree is clean after the commit the Stop gate allows (`HG-STOP-CLEAN-TREE`); when anything untracked remains (this worktree has `?? .local/`, a `gh` state file) it denies `HG-STOP-STALE-TREE`: 9 such denials on 2026-11-26, each costing one more `hkit verify --diff`.

## 2. Target Behavior

### 2.1 Test telemetry (AC-1)

- New `.cargo/config.toml`:
  ```toml
  [env]
  HKIT_OTEL_JSONL = { value = "", force = true }
  TRACEPARENT = { value = "", force = true }
  TRACESTATE = { value = "", force = true }
  ```
  `tool_spans::sink()` already treats an empty value as no sink, and an empty `TRACEPARENT` yields no trace id. Tests that need a sink set it themselves under `ENV_LOCK` (as `tool_spans` tests do). Accepted effect: `cargo run` also gets no sink; the installed `hkit` and `target/*/hkit` run directly are unaffected.
- `run.rs` `run_start_impl` sets `TRACEPARENT`/`TRACESTATE` process-wide, and three tests in `run_tests.rs` (`run_start_writes_meta_traceparent_and_otlp_file`, `run_end_fails_closed_without_receipt`, `worker_env_prints_valid_traceparent_format`) leave them set; the last one does not even take `ENV_LOCK`. All three take `crate::tests::ENV_LOCK` and, before releasing it, remove `TRACEPARENT`, `TRACESTATE`, `ORCA_RUN_ID`, `ORCA_WORKSPACE_ID` and `ORCA_AGENT`; otherwise the AC-1 env test fails whenever it runs after them in the same `hkit` test binary.
- `test_evidence_receipt_contract_and_live_hkit_hooks` moves unchanged in purpose from `test_medallion.py` (750 lines, at the budget) to `data-ml/tests/test_contracts.py`, takes `tmp_path`, and runs both `hkit hook pre` calls with `["--repo", str(tmp_path)]`, `cwd=tmp_path` and `env` = `os.environ` minus the three variables. It asserts the two exit codes as today, that `tmp_path/.storage/harness/hook_events.jsonl` has the `HG-NO-VERIFY-BYPASS` event, and that the repo's own events file has the same size before and after (0 when absent).
- The coordinator deletes the stray `.storage/` trees in `crates/hkit-cli/`, `data-ml/` and `data-ml/src/hkit_data/` (gitignored derived state) after merge.

### 2.2 Worker events (AC-2, AC-3)

Simplest mechanism: the removal command already passes through PreToolUse in the parent's session, so the hook copies the file just before the tool deletes it. No new command, no metrics change, no Orca-specific config.

- Core (`shell_policy.rs`): `pub fn worktree_removal_paths(cmd: &str) -> Vec<String>`, pure, built on `split_shell_segments`, `tokenize_shell` and `find_command_head`. The head is `orca` (file name of the token, so `/usr/local/bin/orca` counts) followed by `worktree rm`, or `git` followed by `worktree remove`. For `orca`, the value of `--worktree` / `--worktree=` must start with `path:`; for `git`, global options before `worktree` are skipped with the existing `scan_git_globals` (so `git -C <repo> worktree remove <p>` counts, and a relative `<p>` then resolves against the `-C` directory), and the path is the first token after `remove` that is not `-f`, `--force` or `--`.
- CLI (`loop_guard_state.rs`, next to `note_pre_command`): `pub(crate) fn harvest_worker_events(root: &Path, cmd: &str)`: for each path from the core, resolve against `root` when relative; skip when it canonicalizes to `root`; when `<p>/.storage/harness/hook_events.jsonl` is a file (`fs::metadata(..).is_file()`), `create_dir_all(root/.storage/harness/worker_events)` and `fs::copy` to `<file name of p>.jsonl`. Errors are ignored.
- `dispatch_pre` (`hook.rs`) calls it once, after the final decision, only when that decision is `Allow` and `receipt_cmd` (the extracted command text) is `Some`. `receipt_cmd` is moved into `pre_receipt_gate` today (`hook.rs:365`); that call becomes `receipt_cmd.as_deref().and_then(|text| crate::hook_state::pre_receipt_gate(&root, text))`.
- The orchestrate skill and the handoff say to remove worktrees with `--worktree path:<p>` (T04).

### 2.3 Content-bound tree hash (AC-4)

`compute_working_tree_hash(repo)` keeps its signature and the `blake3:` prefix and becomes:

1. `git ls-files -s -z`: index entries `(mode, blob, path)`.
2. `git diff --name-only -z` (worktree vs index) and `git ls-files --others --exclude-standard -z`: paths whose content differs from the index or that are untracked, deduplicated.
3. For those paths, by `fs::symlink_metadata` (never `fs::metadata`, which follows links): a regular file gets its blob id from `git hash-object --` (no `-w`, at most 256 paths per call, output in input order), with mode `100755` when executable else `100644`; `NotFound` drops the entry; anything else (symlink, directory, submodule) keeps the index entry.
   `run_cmd_in` merges stderr into its output, so the output of a git call that exits non-zero is never parsed: a failed `ls-files`/`diff` contributes no entries and a failed `hash-object` chunk keeps those paths' index entries (a non-git directory hashes the empty list).
4. Hash the sorted `(path, mode, blob)` list with blake3 (`\0` separators).

`git hash-object` applies the same filters as `git add`, so the hash is invariant under `git add` and `git commit`, and `HEAD` is no longer an input (the receipt keeps `git_sha` separately). The Stop gate, the receipt schema and `verify.rs` do not change.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `.cargo/config.toml` (new, 2.1), `crates/hkit-cli/src/run_tests.rs` (`ENV_LOCK` + env cleanup in the three tests, 2.1), `data-ml/tests/test_medallion.py` (remove the live-hook test), `data-ml/tests/test_contracts.py` (the moved test, preceded by `# SPEC-H15:AC-1`), `crates/hkit-cli/src/config_tests.rs` (one test `cargo_test_env_has_no_agent_trace_sink`, preceded by `// SPEC-H15:AC-1`, that takes `crate::tests::ENV_LOCK` and asserts the three variables are unset or empty) | AC-1 | — | `HKIT_OTEL_JSONL=.storage/x/ TRACEPARENT=00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01 cargo test -p hkit-cli cargo_test_env` and `cargo test --workspace` (the env test must pass in the full run) and `cargo build --release -p hkit-cli && cd data-ml && uv run pytest -q tests/test_contracts.py tests/test_medallion.py && uv run ruff format --check tests && uv run ruff check tests` |
| **T02** | `crates/hkit-core/src/shell_policy.rs` (`worktree_removal_paths`), `crates/hkit-core/src/shell_policy_tests.rs` (one table test, preceded by `// SPEC-H15:AC-2`: both `--worktree` spellings, `name:`/`id:` selectors, `git worktree remove -f <p>`, a quoted path, `git worktree remove -- <p>`, `git -C <repo> worktree remove <p>`, a `&&` chain with two removals, `orca worktree list`, `git worktree add`), `crates/hkit-cli/src/loop_guard_state.rs` (`harvest_worker_events`), `crates/hkit-cli/src/hook.rs` (one call and the `as_deref()` change, 2.2), `crates/hkit-cli/src/hook_tests.rs` (one test `worker_events_copied_before_worktree_removal`, preceded by `// SPEC-H15:AC-3`: temp parent repo + temp child dir with an events file; `dispatch_pre` with a Claude Bash payload whose `cwd` is the parent copies it; a `name:` selector, a missing source and a denied command (e.g. the removal chained with `git commit -n`) copy nothing; the exit code is the same as without the child file) | AC-2, AC-3 | — | `cargo test -p hkit-core worktree_removal && cargo test -p hkit-cli worker_events && cargo clippy --workspace --all-targets -- -D warnings` |
| **T03** | `crates/hkit-cli/src/hook_state.rs` (`compute_working_tree_hash`, 2.3), `crates/hkit-cli/src/hook_state_tests.rs` (one test `tree_hash_binds_content_not_commits`, preceded by `// SPEC-H15:AC-4`, using `git_repo_with`: untracked file present; hash equal across `git add` and `git commit`; differs after an edit, a delete, a new untracked file; `.git/objects` file count unchanged by hashing; then a receipt written by `verify::run_verify_with` on a staged change (fixture as in `verify_rules.rs` around lines 372-398: `harness.yaml` + `Cargo.toml` + `verify_commands: {rust: ["echo 1 passed format"]}`), a commit, and `evaluate_stop_with_cap` with a scoped payload returns `HG-STOP-OK`; also a symlink and a non-git directory per 2.3; `hook_state.rs` stays <= 750 lines formatted) | AC-4 | — | `cargo test -p hkit-cli tree_hash && cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings` |
| **T04** | Coordinator: `docs/tasks/SPEC-H15/*`, this spec (`status: active`, log), `docs/INDEX.md`, `skills/orchestrate/SKILL.md` (remove with `--worktree path:<p>`), delete the stray `.storage/` trees (2.1); rebuild and reinstall `hkit`; section 5 | — | T01, T02, T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Every owned file stays <= 750 lines formatted (`hook.rs` 693, `hook_state.rs` 683, `shell_policy.rs` 563, `loop_guard_state.rs` 434, `test_medallion.py` 750 before).

## 4. Non-Goals

- No change to metrics readers or `dogfood_metrics.py`; `worker_events/*.jsonl` is read by globbing.
- No harvest for removals by `name:`, `id:`, `branch:` or other selectors, or by `rm -rf`.
- Permission changes other than the executable bit (e.g. `0644` vs `0600`) and the targets of symlinks do not change the tree hash; the executable bit does, as it does for `git add`.
- No change to the Stop gate rules, the receipt format or `hkit verify`.

## 5. Verification (T04)

With the reinstalled `hkit`: (1) in this worktree, `git add <file> && hkit verify --diff && git commit -F <msg>` with `.local/` untracked, then `hkit hook stop` with a scoped payload prints `HG-STOP-OK`; (2) `HKIT_OTEL_JSONL=.storage/x/ mise run test-all` leaves the repo's `hook_events.jsonl` size unchanged and creates no `.storage/` under `crates/` or `data-ml/`; (3) the first `orca worktree rm --worktree path:<child>` of this spec leaves `.storage/harness/worker_events/<child>.jsonl`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02, T03 | `opencode/hy4-flash-free` |
| 2 | T04 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_2f2b8557528a`, `83d5a9d`): as specified; `cargo test --workspace` 380 passed after merge, pytest contracts + medallion 54 passed, no new `crates/hkit-cli/.storage`. Accepted flake risk: the moved pytest asserts the repo's own `hook_events.jsonl` keeps its size, so it fails if another agent acts in the same worktree while it runs.
- T02 (`ctx_0c3414c7b04f`, `5f62fea`): as specified; probed with the worker's debug `hkit`, both `--worktree path:` spellings copy the file; 378 passed.
- T03 (`ctx_e28ce402f542`, `95705e0`): review found that a repo in a subdirectory of its git toplevel hashed wrong paths from `git diff --name-only`; fix `ctx_9a9b22982eb9` (`b452264`) adds `--relative` and a `sub/` assertion (RED first); 379 passed; `hook_state.rs` 739 lines.
- T04: stray `.storage/` trees under `crates/hkit-cli/`, `data-ml/`, `data-ml/src/hkit_data/` held only 11 `trace.otlp.json` files and were deleted; `hkit` rebuilt and reinstalled.
- Section 5, with the reinstalled `hkit`: (1) after `git add && hkit verify --diff && git commit` of `834ade4` with `.local/` untracked, `hkit hook stop` with `{"session_id": ...}` returned `HG-STOP-OK`; (2) `HKIT_OTEL_JSONL=.storage/x/ mise run test-all` passed (cargo 380, data-ml 352, tests/ 112 + 74 skipped, harness 60), the repo's `hook_events.jsonl` kept its size (3213089 bytes) and no `.storage/` appeared under `crates/` or `data-ml/`; (3) `orca worktree rm --worktree path:<p>` of `h15-t01..t03` left `worker_events/h15-t0N.jsonl` with the source sizes. `mise run ci-gate` and `hkit verify --layer contract` pass.
