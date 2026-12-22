---
type: Spec
id: SPEC-H17
title: Antigravity PostToolUse Contract and Harness Hygiene
description: "Antigravity PostToolUse/SessionStart output becomes the `{}` its contract expects; worktree removals that would lose a worker's hook events are denied until they name a literal path; read-only git plumbing is allowed on Bronze; test-adapters runs every adapter test; the SPEC-H16 advisory is measured on real OpenCode and Antigravity sessions."
rag_index: false
tags: [spec, hooks, antigravity, shell-policy, hygiene]
related:
  - docs/specs/SPEC-H15-dogfood-telemetry-and-commit-flow.md
  - docs/specs/SPEC-H16-context-budget-on-all-hosts.md
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-core/src/hooks.rs
  - mise.toml
updated: 2026-11-27T03:00:00Z
horizon: V1
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`hkit hook post --host antigravity --require-harness-yaml` in a repo with `harness.yaml` prints exactly `{}` on stdout and exits 0 for an agy `PostToolUse` payload and for an agy `SessionStart` payload; the hook event is still recorded with its real decision; `hkit hook pre --host antigravity` still prints `{\"decision\":\"allow\"}` for an allowed command and `hkit hook stop --host antigravity` on a clean tree still prints `{\"decision\":\"allow\"}` with exit 0."
  AC-2: "`evaluate_pre_tool_use` denies with `HG-WORKTREE-RM-LITERAL` a shell segment `orca worktree rm` whose `--worktree` value is missing or not `path:<p>`, and an `orca worktree rm` or `git worktree remove` segment whose extracted path contains `$`, a backtick, `*`, `?` or `[`; `orca worktree rm --help` / `-h` and a literal path (`path:/x/child`, `git worktree remove -f /x/child`) stays allowed, and `worktree_removal_paths` returns the same values as before."
  AC-3: "`evaluate_pre_tool_use` allows `git -C <protected> <sub>` for `sub` in `ls-tree`, `cat-file`, `rev-list`, `for-each-ref`, `show-ref`, `merge-base`, `shortlog` (and still `blame`); denies with `HG-BRONZE-READONLY` `cat-file --textconv`, `cat-file --filters`, `update-ref`, `fetch`, `gc` and `branch -D x` on a protected repo; the Bronze git allowlist exists once, in `bronze.rs`."
---

# SPEC-H17 — Antigravity PostToolUse Contract and Harness Hygiene

> **Baseline:** `main` @ `da7f565` (SPEC-H16 merged). **Horizon:** V1. **Review (Gemini):** r1 `ctx_74df79866101` FAIL, 1 P0 (the Bronze git allowlist also lives in `bronze.rs`, outside T02), 2 P1 (`cat-file --textconv/--filters` run external filters; the `agy_json` move is replaced by deleting a redundant agy branch in `dispatch_stop`), 4 P2 (`--help`, `hook stop` in the AC-1 test, `?`/`[` rows, `git ls-files` note); report `.storage/handoff/spec-h17-review-r1.md`, all applied. The P0 was narrow, so execution starts without an r2 (memory `spec-review-loop-cap`). **Source:** owner's go-ahead on 2026-11-27 for "2, 1, 3" of the post-H16 options: the SPEC-H16 out-of-scope note (agy PostToolUse prints `{"decision":"allow"}`), the H16 advisory measurement, and the hygiene items from the H16 handoff Gotchas plus one Bronze false denial found while preparing this spec.

## 1. Problem

1. **Antigravity PostToolUse output.** The agy hook contract (`strings $(readlink -f /opt/homebrew/bin/agy)`, section "2. `PostToolUse` Contract") says: "Output (stdout): Expects an empty JSON object `{}`". `dispatch_post` (`crates/hkit-cli/src/hook.rs:500`) calls `emit_decision`, which for `HostKind::Agy` prints `agy_json(decision, "deny")` (`hook_state.rs:581`): `{"decision":"allow"}` on allow and `{"decision":"deny","reason":...}` on deny. agy ignores both (a post deny has no effect there; the pre hook is the gate), and the same path serves agy `SessionStart`, whose contract only reads `injectSteps`. `no_harness` already prints `{}` for post (`empty: true`).
2. **Lost worker events.** `harvest_worker_events` (`loop_guard_state.rs:62`) copies a child worktree's `hook_events.jsonl` only when `worktree_removal_paths` can read a literal path from the command. `for n in t01 t02; do orca worktree rm --worktree path:$WT/$n; done` or `--worktree name:child` / `id:child` remove the worktree and its events silently (the H16 worker events were lost this way).
3. **Bronze false denial.** `git -C <alti> ls-tree --name-only main docs/specs/` is denied `HG-BRONZE-READONLY` ("mutating git subcommand 'ls-tree'"): `is_read_only_git_subcmd` (`shell_policy.rs:578`) lists only porcelain reads. The Bronze git allowlist also exists twice: `check_git_segment` denies `-C <protected>` with its own list, then `check_protected_shell_mutation` -> `check_read_only_git` (`bronze.rs:229-237`) applies a second, stricter list with flag bans (`--textconv`, `--ext-diff`, ...). They have drifted: `blame` passes `bronze.rs` but not `shell_policy.rs`; `branch -D` passes `shell_policy.rs` and is caught only by `bronze.rs`. `names_protected` (`bronze.rs:85`) already checks every token with `path_hits_protected`, so it sees the `-C <dir>` that `check_git_segment` checks.
4. **Adapter tests.** `mise run test-adapters` names three files and skips `adapters/opencode_plugin_v2.test.ts`; `bun test adapters/` runs all four (35 tests).
5. **Advisory not measured.** Since SPEC-H16 was installed, the session stores of this repo hold only Claude sessions (`context_warned`/`context_shown` 0); no OpenCode or Antigravity session has crossed a level yet, and worker stores are deleted with their worktrees.

## 2. Target Behavior

### 2.1 Antigravity post output (AC-1)

- `hook.rs` `dispatch_post`: the final `emit_decision(&decision, hk)` call becomes: for `HostKind::Agy` print `{}` and return 0; every other host is unchanged. `record_hook_event` and `tool_spans::on_post` still run before it with the real decision. PreInvocation, compaction and `no_harness` paths are untouched (they already print their contract shape).
- `hook.rs` is 749 formatted lines. Room comes from a subtraction: `dispatch_stop` ends with `if hk == HostKind::Agy { println!("{}", agy_json(&decision, "continue")); return 0; }` (`hook.rs:581-584`) before `emit_stop(&decision, hk)`, and `emit_stop` -> `stop_render` already prints exactly `agy_json(decision, "continue")` with code 0 for `HostKind::Agy` (`hook_state.rs:619`). Delete those 4 lines; formatted `hook.rs` stays <= 749. `agy_json`, `util.rs` and `hook_state.rs` do not change.

### 2.2 Literal worktree removals (AC-2)

- `shell_policy.rs`: new `pub(crate) fn check_worktree_removal(head: &str, args: &[String]) -> Option<HookDecision>` that reuses `orca_removal_path` / `git_removal_path`. For `head == "orca"` with `args[0..2] == ["worktree", "rm"]` and no `--help` / `-h` in `args[2..]`: deny when `orca_removal_path(args)` is `None` or the path is not literal. For `head == "git"`: deny only when `git_removal_path(args)` is `Some(p)` and `p` is not literal (a `git worktree remove` with no path fails in git itself). Literal = contains none of `$`, `` ` ``, `*`, `?`, `[`. The tokenizer strips quotes, so a single-quoted `'$x'` is also denied; that is accepted (no real worktree path contains these characters).
- Deny text: rule `HG-WORKTREE-RM-LITERAL`, reason "worktree removal target is not a literal path; its hook events would be lost", remediation "Run one `orca worktree rm --worktree path:<absolute path>` (or `git worktree remove <path>`) per worktree, with the path written out."
- `hooks.rs` `evaluate_pre_tool_use`: in the segment loop, call `check_worktree_removal(cmd_name, &tokens[cmd_idx + 1..])` before `check_protected_shell_mutation`. The `do` / `then` heads are already skipped by `find_command_head`, so a `for ... do orca worktree rm ...` segment is seen.

### 2.3 Read-only git plumbing (AC-3)

- One allowlist: delete the `if let Some(dir) = repo_dir { ... }` Bronze block from `check_git_segment` (`shell_policy.rs:521-524`) and the then-unused `is_read_only_git_subcmd` (`shell_policy.rs:578-601`); `check_git_segment` loses its `protected` parameter (its only use) and `hooks.rs:99` drops the argument. `check_protected_shell_mutation` still runs for every git segment that names a protected path.
- `bronze.rs` `check_read_only_git` match: `"ls-tree" | "rev-list" | "for-each-ref" | "show-ref" | "merge-base" | "shortlog"` join the `=> true` arm, and `"cat-file" => !long_banned(&["textconv", "filters"])` (both run configured external filters). None of these writes refs, objects, config or the index.

### 2.4 Adapter tests

- `mise.toml` `[tasks.test-adapters]` `run = "bun test adapters/"`; its description names all adapter tests.

### 2.5 Measurement (T03, no code)

During this spec's own execution the coordinator records the advisory on real sessions: the Gemini review session (agy, `PreInvocation`) in this worktree's `.storage/state/sessions/*/loop_guard.json`, and each OpenCode worker's store in its child worktree, read BEFORE `orca worktree rm`. Session ids are matched to hosts through `hook_events.jsonl` (`payload_preview.session_id`, shard = first 16 hex of blake3). Result (sessions per host, `context_warned` levels, peak context where known) goes into section 6.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/hook.rs` (2.1), `crates/hkit-cli/tests/agy_hook_output.rs` (new binary test, first line after the module doc `// SPEC-H17:AC-1`: temp repo with `harness.yaml` (`version: 1`, `project_name`, `stacks: [rust]`), run `env!("CARGO_BIN_EXE_hkit")` with stdin payloads carrying `conversationId` and `workspacePaths: [<temp repo>]`: `hookEventName` `PostToolUse` with a `toolCall` `run_command` -> stdout trimmed is `{}`, exit 0, and `.storage/harness/hook_events.jsonl` gained a line; `SessionStart` -> `{}`, exit 0; `hook pre` with `toolCall` `run_command` `CommandLine: "ls"` -> stdout parses to `{"decision":"allow"}`; `hook stop` with a `Stop` payload (`terminationReason: "NO_TOOL_CALL"`, `fullyIdle: true`) on the temp repo after `git init` and one commit of `harness.yaml` -> exit 0 and stdout parses to `{"decision":"allow"}`; the test file must be `git add`ed before `hkit verify --layer contract`, which finds tests through `git ls-files`) | AC-1 | — | `cargo test -p hkit-cli --test agy_hook_output && cargo test -p hkit-cli hook && cargo clippy -p hkit-cli --all-targets -- -D warnings`; formatted `hook.rs` <= 749 |
| **T02** | `crates/hkit-core/src/shell_policy.rs` (2.2, 2.3), `crates/hkit-core/src/bronze.rs` (2.3), `crates/hkit-core/src/hooks.rs` (one call and one argument, 2.2, 2.3), `crates/hkit-core/src/shell_policy_tests.rs` (one table test preceded by `// SPEC-H17:AC-2` that calls `crate::evaluate_pre_tool_use` with Bash inputs: denied `orca worktree rm --worktree name:c`, no `--worktree`, `path:/x/child?`, `path:/x/[ab]`, `path:$WT/c`, `path:/x/$(echo c)`, `` path:/x/`c` ``, `path:/x/*`, `for n in a b; do orca worktree rm --worktree path:/x/$n; done`, `git worktree remove /x/$n`; allowed `orca worktree rm --worktree path:/x/child`, `orca worktree rm --help`, `git worktree remove -f /x/child`, `orca worktree list`; and a second table test preceded by `// SPEC-H17:AC-3` with a protected repo (`protected_paths` input as the existing Bronze tests build it): `ls-tree`, `cat-file -p HEAD`, `rev-list`, `for-each-ref`, `show-ref`, `merge-base`, `shortlog`, `blame` allowed; `cat-file --textconv HEAD:a`, `cat-file --filters HEAD:a`, `update-ref`, `fetch`, `gc`, `branch -D x` denied `HG-BRONZE-READONLY`; all existing `bronze_tests.rs` and `shell_policy_tests.rs` tests stay unchanged and passing; the existing `worktree_removal_paths_table` test stays unchanged and passing), `mise.toml` (2.4) | AC-2, AC-3 | — | `cargo test -p hkit-core shell_policy && cargo test -p hkit-core hooks && cargo clippy -p hkit-core --all-targets -- -D warnings && mise run test-adapters` (4 files, 35 pass) |
| **T03** | Coordinator: `docs/tasks/SPEC-H17/*`, this spec (`status: active`, log, 2.5 result), `docs/INDEX.md`; rebuild and reinstall `hkit`; section 5 | — | T01, T02 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `hook.rs` 749, `bronze.rs` 671, `shell_policy.rs` 625, `shell_policy_tests.rs` 458, `hooks.rs` 338; every file stays <= 750 formatted. T01 and T02 share no file.

## 4. Non-Goals

- No relay of an agy post deny reason to the model (agy PostToolUse has no channel; a deny that matters is enforced in pre).
- No harvesting through `xargs`, `bash -c`, scripts or `orca` selectors other than `path:`; they are denied (2.2) or out of reach of the pre hook.
- No harvest of the session stores (`.storage/state/sessions`) of a removed worktree; 2.5 reads them by hand for this one measurement.
- No change to the advisory text, levels or `context_budget` config.

## 5. Verification (T03)

With the reinstalled `hkit`: (1) in a temp repo with `harness.yaml`, an agy `PostToolUse` payload piped to `hkit hook post --host antigravity --require-harness-yaml` prints `{}`, exit 0; (2) `hkit hook pre --host claude` with `{"tool_name":"Bash","tool_input":{"command":"for n in a; do orca worktree rm --worktree path:/tmp/x/$n; done"}}` denies `HG-WORKTREE-RM-LITERAL`, and with `path:/tmp/x/a` allows; (3) the same pre hook allows `git -C /Users/shibuka/Projetos/alti ls-tree --name-only main` (run from a file, see the Bronze shell gotcha) and still denies `git -C <alti> fetch`; (4) `mise run test-adapters` runs 4 files.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 | `cent-ai/deepseek-v4.1-flash-free` (owner, 2026-11-27) |
| 2 | T03 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_e2d07a210dc2`, `35114b7`): as specified; `hook.rs` +4/-4 (749 lines), `agy_hook_output.rs` 4 binary tests; RED showed `{"decision":"allow"}` for PostToolUse and SessionStart. Probed with the worker's debug `hkit`: a dirty-tree agy Stop still prints `{"decision":"continue",...}` (exit 0) after the redundant branch was deleted, and a failed-command PostToolUse prints `{}`.
- T02 (`ctx_3492a6b61cef`, `61e29ac`): as specified, plus one approved assertion change outside its Owns: the SPEC-H15 test `worker_events_copied_before_worktree_removal` now expects the `name:` selector to be denied (2) instead of allowed; the "no events copied" assertion is unchanged. `shell_policy.rs` lost the duplicate Bronze block and `is_read_only_git_subcmd` (net -25 lines outside the new check). Probed with the worker's debug `hkit`: `probe-h10.sh` (40) and `probe-h11.sh` (33) are byte-identical to the installed `hkit`; the new `probe-h17.sh` (21 cases) gives 4 `HG-WORKTREE-RM-LITERAL`, 5 `HG-BRONZE-READONLY`, 11 allows as expected (the 12th, a `git commit` naming the words in its message, stops at `HG-COMMIT-NO-RECEIPT` in the scratch repo, as before).
- Both worktrees were removed with one literal `orca worktree rm --worktree path:<p>` each; `worker_events/h17-t01.jsonl` and `h17-t02.jsonl` were harvested.
- 2.5 measurement (session stores read before removal; OpenCode peaks from `session_message` token counts, read under the SPEC-H12 jail): the Gemini r1 review (agy) reached `context_warned: 2` (both 60% and 80% of 300k), delivered by `PreInvocation`; the two OpenCode workers peaked at 47,693 and 68,149 context tokens (`context_warned: 0`, correct: below the 180k first level), and the SPEC-H16 workers at 53,721-121,192. With `tokens: 300000` the advisory never fires on free-model workers; only the coordinator and the Gemini reviews reach it.
- T03: `hkit` rebuilt and reinstalled; section 5 (1)-(4) pass with it (agy PostToolUse `{}` exit 0; `probe-h17.sh` as above; `test-adapters` 35 pass across 4 files).
