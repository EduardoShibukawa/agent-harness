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
updated: 2026-11-27T02:00:00Z
horizon: V1
adrs: []
status: draft
acs:
  AC-1: "`hkit hook post --host antigravity --require-harness-yaml` in a repo with `harness.yaml` prints exactly `{}` on stdout and exits 0 for an agy `PostToolUse` payload and for an agy `SessionStart` payload; the hook event is still recorded with its real decision; `hkit hook pre --host antigravity` still prints `{\"decision\":\"allow\"}` for an allowed command and `hkit hook stop --host antigravity` output is unchanged."
  AC-2: "`evaluate_pre_tool_use` denies with `HG-WORKTREE-RM-LITERAL` a shell segment `orca worktree rm` whose `--worktree` value is missing or not `path:<p>`, and an `orca worktree rm` or `git worktree remove` segment whose extracted path contains `$`, a backtick, `*`, `?` or `[`; a literal path (`path:/x/child`, `git worktree remove -f /x/child`) stays allowed, and `worktree_removal_paths` returns the same values as before."
  AC-3: "`git -C <protected> <sub>` is allowed for `sub` in `ls-tree`, `cat-file`, `rev-list`, `for-each-ref`, `show-ref`, `merge-base`, `blame`, `shortlog`; `update-ref`, `fetch`, `gc` and `branch -D` on a protected repo are still denied with `HG-BRONZE-READONLY`."
---

# SPEC-H17 — Antigravity PostToolUse Contract and Harness Hygiene

> **Baseline:** `main` @ `da7f565` (SPEC-H16 merged). **Horizon:** V1. **Source:** owner's go-ahead on 2026-11-27 for "2, 1, 3" of the post-H16 options: the SPEC-H16 out-of-scope note (agy PostToolUse prints `{"decision":"allow"}`), the H16 advisory measurement, and the hygiene items from the H16 handoff Gotchas plus one Bronze false denial found while preparing this spec.

## 1. Problem

1. **Antigravity PostToolUse output.** The agy hook contract (`strings $(readlink -f /opt/homebrew/bin/agy)`, section "2. `PostToolUse` Contract") says: "Output (stdout): Expects an empty JSON object `{}`". `dispatch_post` (`crates/hkit-cli/src/hook.rs:500`) calls `emit_decision`, which for `HostKind::Agy` prints `agy_json(decision, "deny")` (`hook_state.rs:581`): `{"decision":"allow"}` on allow and `{"decision":"deny","reason":...}` on deny. agy ignores both (a post deny has no effect there; the pre hook is the gate), and the same path serves agy `SessionStart`, whose contract only reads `injectSteps`. `no_harness` already prints `{}` for post (`empty: true`).
2. **Lost worker events.** `harvest_worker_events` (`loop_guard_state.rs:62`) copies a child worktree's `hook_events.jsonl` only when `worktree_removal_paths` can read a literal path from the command. `for n in t01 t02; do orca worktree rm --worktree path:$WT/$n; done` or `--worktree name:child` / `id:child` remove the worktree and its events silently (the H16 worker events were lost this way).
3. **Bronze false denial.** `git -C <alti> ls-tree --name-only main docs/specs/` is denied `HG-BRONZE-READONLY` ("mutating git subcommand 'ls-tree'"): `is_read_only_git_subcmd` (`shell_policy.rs:578`) lists only porcelain reads.
4. **Adapter tests.** `mise run test-adapters` names three files and skips `adapters/opencode_plugin_v2.test.ts`; `bun test adapters/` runs all four (35 tests).
5. **Advisory not measured.** Since SPEC-H16 was installed, the session stores of this repo hold only Claude sessions (`context_warned`/`context_shown` 0); no OpenCode or Antigravity session has crossed a level yet, and worker stores are deleted with their worktrees.

## 2. Target Behavior

### 2.1 Antigravity post output (AC-1)

- `hook.rs` `dispatch_post`: the final `emit_decision(&decision, hk)` call becomes: for `HostKind::Agy` print `{}` and return 0; every other host is unchanged. `record_hook_event` and `tool_spans::on_post` still run before it with the real decision. PreInvocation, compaction and `no_harness` paths are untouched (they already print their contract shape).
- `hook.rs` is 749 formatted lines: move `agy_json` (`hook.rs:739-744`) to `util.rs` next to `agy_allow_json` (it calls `crate::hook::deny_reason`), and update the `use` lines in `hook.rs` and `hook_state.rs`. Formatted `hook.rs` stays <= 750.

### 2.2 Literal worktree removals (AC-2)

- `shell_policy.rs`: new `pub(crate) fn check_worktree_removal(head: &str, args: &[String]) -> Option<HookDecision>` that reuses `orca_removal_path` / `git_removal_path`. For `head == "orca"` with `args[0..2] == ["worktree", "rm"]`: deny when `orca_removal_path(args)` is `None` or the path is not literal. For `head == "git"`: deny only when `git_removal_path(args)` is `Some(p)` and `p` is not literal (a `git worktree remove` with no path fails in git itself). Literal = contains none of `$`, `` ` ``, `*`, `?`, `[`. The tokenizer strips quotes, so a single-quoted `'$x'` is also denied; that is accepted (no real worktree path contains these characters).
- Deny text: rule `HG-WORKTREE-RM-LITERAL`, reason "worktree removal target is not a literal path; its hook events would be lost", remediation "Run one `orca worktree rm --worktree path:<absolute path>` (or `git worktree remove <path>`) per worktree, with the path written out."
- `hooks.rs` `evaluate_pre_tool_use`: in the segment loop, call `check_worktree_removal(cmd_name, &tokens[cmd_idx + 1..])` before `check_protected_shell_mutation`. The `do` / `then` heads are already skipped by `find_command_head`, so a `for ... do orca worktree rm ...` segment is seen.

### 2.3 Read-only git plumbing (AC-3)

- `is_read_only_git_subcmd` adds `ls-tree`, `cat-file`, `rev-list`, `for-each-ref`, `show-ref`, `merge-base`, `blame`, `shortlog` to the plain read-only list (none of them writes refs or objects).

### 2.4 Adapter tests

- `mise.toml` `[tasks.test-adapters]` `run = "bun test adapters/"`; its description names all adapter tests.

### 2.5 Measurement (T03, no code)

During this spec's own execution the coordinator records the advisory on real sessions: the Gemini review session (agy, `PreInvocation`) in this worktree's `.storage/state/sessions/*/loop_guard.json`, and each OpenCode worker's store in its child worktree, read BEFORE `orca worktree rm`. Session ids are matched to hosts through `hook_events.jsonl` (`payload_preview.session_id`, shard = first 16 hex of blake3). Result (sessions per host, `context_warned` levels, peak context where known) goes into section 6.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/hook.rs` (2.1), `crates/hkit-cli/src/util.rs` (`agy_json` moved), `crates/hkit-cli/src/hook_state.rs` (`use` line only), `crates/hkit-cli/tests/agy_hook_output.rs` (new binary test, first line after the module doc `// SPEC-H17:AC-1`: temp repo with `harness.yaml` (`version: 1`, `project_name`, `stacks: [rust]`), run `env!("CARGO_BIN_EXE_hkit")` with stdin payloads carrying `conversationId` and `workspacePaths: [<temp repo>]`: `hookEventName` `PostToolUse` with a `toolCall` `run_command` -> stdout trimmed is `{}`, exit 0, and `.storage/harness/hook_events.jsonl` gained a line; `SessionStart` -> `{}`, exit 0; `hook pre` with `toolCall` `run_command` `CommandLine: "ls"` -> stdout parses to `{"decision":"allow"}`) | AC-1 | — | `cargo test -p hkit-cli --test agy_hook_output && cargo test -p hkit-cli hook && cargo clippy -p hkit-cli --all-targets -- -D warnings`; formatted `hook.rs` <= 750, `hook_state.rs` <= 750 |
| **T02** | `crates/hkit-core/src/shell_policy.rs` (2.2, 2.3), `crates/hkit-core/src/hooks.rs` (one call, 2.2), `crates/hkit-core/src/shell_policy_tests.rs` (one table test preceded by `// SPEC-H17:AC-2` that calls `crate::evaluate_pre_tool_use` with Bash inputs: denied `orca worktree rm --worktree name:c`, `--worktree id:c`, no `--worktree`, `path:$WT/c`, `path:/x/$(echo c)`, `` path:/x/`c` ``, `path:/x/*`, `for n in a b; do orca worktree rm --worktree path:/x/$n; done`, `git worktree remove /x/$n`; allowed `orca worktree rm --worktree path:/x/child`, `git worktree remove -f /x/child`, `orca worktree list`; and a second table test preceded by `// SPEC-H17:AC-3` with a protected repo: the eight plumbing reads allowed, `update-ref`, `fetch`, `gc`, `branch -D x` denied `HG-BRONZE-READONLY`; the existing `worktree_removal_paths_table` test stays unchanged and passing), `mise.toml` (2.4) | AC-2, AC-3 | — | `cargo test -p hkit-core shell_policy && cargo test -p hkit-core hooks && cargo clippy -p hkit-core --all-targets -- -D warnings && mise run test-adapters` (4 files, 35 pass) |
| **T03** | Coordinator: `docs/tasks/SPEC-H17/*`, this spec (`status: active`, log, 2.5 result), `docs/INDEX.md`; rebuild and reinstall `hkit`; section 5 | — | T01, T02 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `hook.rs` 749, `hook_state.rs` 738, `util.rs` 543, `shell_policy.rs` 625, `shell_policy_tests.rs` 458, `hooks.rs` 338; every file stays <= 750 formatted. T01 and T02 share no file.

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
