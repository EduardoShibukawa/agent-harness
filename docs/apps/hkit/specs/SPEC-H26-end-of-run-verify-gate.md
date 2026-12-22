---
type: Spec
id: SPEC-H26
title: End-of-Run Verify Gate (auto-verify, receipt cache, subagent links)
description: "Fixes the round-3 alti aging A/B findings. On hosts that can wait, the worker_done/stop receipt gate runs `hkit verify --diff` itself instead of denying for a missing receipt. `hkit verify` reuses a PASS receipt for an unchanged tree. The SPEC-H25 receipt reminder is deleted. Subagent sessions linked only through `synthetic` messages, or through v2 `content` tool parts, are counted."
rag_index: false
tags: [spec, dogfood, receipts, verify, stop-gate, subagents, metrics]
related:
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-cli/src/end_gate.rs
  - crates/hkit-cli/src/verify.rs
  - crates/hkit-cli/src/verify_cache.rs
  - crates/hkit-cli/src/hints.rs
  - adapters/opencode_plugin.ts
  - harness/efficiency_eval.py
created: 2026-11-27T19:00:00Z
updated: 2026-11-27T19:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`end_gate::resolve(repo, decision, prefix, auto, runner)` takes the stop-gate decision from `run_hook_stop`. It runs `runner` (one `hkit verify --diff`) only when `auto` is true and the decision is an auto-verifiable deny: `HG-STOP-NO-RECEIPT`, `HG-STOP-STALE-TREE` or `HG-STOP-EXPIRED-RECEIPT`, or `HG-STOP-VERDICT-FAIL`/`HG-STOP-ZERO-TESTS` when the latest receipt's `working_tree_hash` differs from the current tree. After the run it re-evaluates `run_hook_stop`. A PASS yields **allow** `HG-STOP-AUTO-VERIFY-PASS`. A FAIL yields **deny** `HG-STOP-VERDICT-FAIL` (or `HG-STOP-ZERO-TESTS`) whose reason holds the receipt summary plus up to 5 failure lines from `.storage/receipts/last-fail.log`, capped at 800 chars. If the run exited but the re-evaluation is still an auto-verifiable deny (verify wrote no fresh receipt: invalid config, invalid pack, no stack), it yields **deny** `HG-STOP-VERIFY-ERROR`, whose reason holds the last 5 non-empty lines of `.storage/receipts/end-gate.log` and whose remediation is `Inspect .storage/receipts/end-gate.log, fix it, then resend the same command.` (`HG-DONE`) or `... then finish again.` (`HG-STOP`). Every other decision (allow, tampered, docs-contract, or a FAIL receipt for the current tree) is returned unchanged and the runner is not called."
  AC-2: "The production runner spawns `std::env::current_exe()` with `--compact verify --diff --repo <repo>`, with stdin null, `HKIT_AUTO_VERIFY` removed from the child env (`env_remove`, so a nested `cargo test` never auto-verifies), and stdout and stderr redirected to `.storage/receipts/end-gate.log` (no pipes). It waits at most `END_GATE_BUDGET_SECS = 300` and polls `try_wait`. On timeout, or on a `try_wait` error, it kills and reaps the child (`kill()` then `wait()`). `resolve` then returns **deny** `HG-STOP-VERIFY-TIMEOUT`, with reason `end gate: hkit verify --diff did not finish in 300s; log: .storage/receipts/end-gate.log` and AC-3's prefix-aware remediation line. A spawn error is denied the same way with rule `HG-STOP-VERIFY-ERROR` and reason `end gate: cannot start hkit verify: <error>`."
  AC-3: "`auto` is `std::env::var(\"HKIT_AUTO_VERIFY\") == Ok(\"1\")`. When `auto` is false, an auto-verifiable deny keeps its rule id and reason, and its remediation becomes exactly `Run: hkit verify --diff, then resend the same command.` (prefix `HG-DONE`) or `Run: hkit verify --diff, then finish again.` (prefix `HG-STOP`)."
  AC-4: "`pre_receipt_gate` calls `end_gate::resolve` for a successful `worker_done` (`HG-DONE`) and returns its decision, allow included, with `HG-STOP` remapped to `HG-DONE`. `evaluate_stop_with_cap` calls it on the `run_hook_stop` result before the retry-cap accounting. `git commit` (`HG-COMMIT`) never calls it, and its decisions, reasons and remediations are unchanged."
  AC-5: "`hkit verify` without `--force` and without `--update-ratchet` exits 0 without running any verify command when `.storage/receipts/latest.json` passes `compute_canonical_receipt_hash` and all of these hold: `verdict == PASS`, `working_tree_hash` equals the current tree, age ≤ 3600 s, `layers_checked == [<requested layer>]`, the receipt was made with `--diff` only when the request also has `--diff`, and `ratchet_status == PASS` when `--ratchet` is requested. Outside `--format json` it prints `cached: <receipt_id> already PASS for this tree (use --force to rerun)` with its own `println!`, then calls `output::emit_verify_result(&repo_abs, mode, true, \"\", &r.receipt_hash)` (which prints only `PASS [blake3:..]`, or the single JSON object in json mode). It resets hook state as a PASS does. The check runs after `harness.yaml` and the packs load, so an invalid config still exits 1. `--force` always reruns."
  AC-6: "`hints.rs` has no `RECEIPT_REMINDER`, no `is_test_runner_command` and no `receipt-reminder` claim, and the SPEC-H25:AC-5 test is deleted. A `shell` post hook running `uv run pytest -q` delivers no hint."
  AC-7: "`adapters/opencode_plugin.ts` `runHkit` sets `HKIT_AUTO_VERIFY=1` in the child env (`{...process.env, HKIT_AUTO_VERIFY: \"1\"}`) for `hook pre` and `hook stop`, and not for `hook post`. Pre and stop keep no timeout. No other adapter sets it."
  AC-8: "`subagent_session_ids(export)` returns de-duplicated child session ids in message order from three link forms: (a) tool parts named `subagent` or `task` (`tool` or `name`) under `parts` **or** `content`, from `state.metadata.sessionID`; (b) messages with `type == \"synthetic\"` whose `metadata.source == \"subagent\"`, from `metadata.childID`. Non-subagent synthetic messages are ignored."
---

# SPEC-H26 — End-of-Run Verify Gate

> **Baseline:** `main` @ `e3ab127`. **Horizon:** V2. **Source:** the round-3 SPEC-H24/H25 alti aging A/B (2026-11-27, `.storage/dogfood-h24/round3/`, SPEC-H25 §6). The owner's decision: "o gate deveria rodar no final" and "ele só precisa rodar no final de tudo". Make it a hook, not model discipline. **Review (Gemini):** r1 `ctx_447836a11fc3` FAIL, 1 P0, 4 P1, 2 P2 (`.storage/handoff/spec-h26-review-r1.md`).
  - P0: `emit_verify_result` drops the logs on PASS, so AC-5 now prints `cached:` itself.
  - P1: `HKIT_AUTO_VERIFY` must not leak into the verify child (`env_remove`), and tests calling `run_verify_with` must not hold `ENV_LOCK`; fixtures need `.gitignore` with `.storage/`; a verify that writes no receipt now yields `HG-STOP-VERIFY-ERROR` with the `end-gate.log` tail; the `pre_receipt_gate` tail moves into `end_gate::receipt_gate` to keep `hook_state.rs` ≤ 742 lines.
  - P2: prefix-aware timeout remediation, line ranges, literal AC tokens, lint and env notes.
  All are applied, with no r2 (memory `spec-review-loop-cap`: narrow findings).

## 0. Evidence (round 3, `opencode/hy4-flash-free`, alti @ `a27fd30`)

| median | hk | nh |
|---|---|---|
| active tokens | 189.566 | 194.074 (0,977×) |
| LLM calls / tools | 79 / 102 | 89 / 114 |
| wall (s) | 983 | 682 |
| `pytest tests/` regressions | 0/3 | 1/3 |

1. **M1, the receipt reminder is forgotten.** hk3 got the SPEC-H25 AC-5 reminder at tool call 55 of 99 (15:54:10) and reported 12 minutes later without verifying. It was denied once (`HG-DONE-NO-RECEIPT`, 16:06:21) and then spent 4 calls and 66 s: `skill`, `hkit verify --help`, `hkit verify --diff`, resend. Pass criterion (c) failed.
2. **M2, redundant verifies.** hk2 ran 4 `hkit.verify` (FAIL, then 3 PASS, 26–73 s each) and hk1 ran 3 (FAIL, then 2 PASS). Re-verifying an unchanged tree reruns the whole UI rule (170 tests). `verify.rs:407-650` has no reuse of an existing receipt.
3. **M4, a subagent was missed.** nh1 spawned an `explore` child (`ses_de254a6e1ffeOm0iHol5ejd51O`, 2 LLM calls, ~8k tokens), and `subagent_sessions` was 0. Probing the raw parent export (`opencode --standalone session export`, with no worker live) shows that the export is the v2 shape:
   - messages carry `type` and `content`, not `parts`;
   - two tool parts in `content` have `name: subagent` and `state.metadata.sessionID` = that child (the same id twice);
   - one message `type: synthetic` has `metadata: {source: subagent, childID: <same id>, agent: Explore}`.
   `efficiency_eval.py:187-210` reads only `message["parts"]`, so it saw neither form.
4. **Host hook timeouts** (for M1's fix):

   | host | pre | stop | source |
   |---|---|---|---|
   | opencode | none | none | `opencode_plugin.ts:48-53` (only `post` sets 3 s) |
   | Claude | 10 s | 15 s | `adapters/claude_settings.json` |
   | antigravity | 10 s | 10 s | `adapters/antigravity_hooks.json` |
   | pi | 5 s | 5 s | `pi_extension.ts:28` |

   Verify took 26–73 s in round 3, so only opencode can wait. opencode and pi both call `hkit hook` without `--host`, so the CLI cannot tell them apart. The adapter that can wait has to say so, which is AC-7's env var.

## 1. Problem

The receipt is a deliverable, but today the model has to remember to produce it. When it forgets, the gate denies, and the model spends calls finding the command. When it remembers too often, it reruns 170 tests on a tree that is already verified. The metrics also undercount subagents in the v2 export shape.

## 2. Target Behavior

### 2.1 End gate (AC-1–AC-4, T02: `crates/hkit-cli/src/end_gate.rs` new, `end_gate_tests.rs` new, `hook_state.rs`)

- New module `end_gate.rs`, declared from `hook_state.rs` with `#[path = "end_gate.rs"] mod end_gate;`; it is not added to `main.rs`. `hook_state.rs` is 738 lines and must stay ≤ 750 formatted, so all logic lives in `end_gate.rs`.
  - `pub(crate) enum VerifyRun { Exited, TimedOut, SpawnFailed(String) }`.
  - `pub(crate) fn spawn_bounded(program: &Path, args: &[&str], dir: &Path, log: &Path, budget: Duration) -> VerifyRun`. It opens `log` (creating `.storage/receipts/` first) and passes it as the child's stdout and stderr (`Stdio::from(file)` and a `try_clone`). It polls `try_wait` every 200 ms, and on timeout it calls `kill()` then `wait()`.
  - `pub(crate) fn resolve(repo: &Path, decision: HookDecision, prefix: &str, auto: bool, runner: &dyn Fn(&Path) -> VerifyRun) -> HookDecision`, which implements AC-1 and AC-3. "Latest receipt tree differs" reads `.storage/receipts/latest.json` (parse errors: not auto-verifiable) and compares it with `compute_working_tree_hash(repo)`. Failure lines come from `last-fail.log`: lines starting with `FAILED `, `ERROR `, `error[` or `error:`, or containing `panicked`. If there are none, use the last 5 non-empty lines. The PASS reason is `end gate ran hkit verify --diff: PASS in <n>s (<summary>)`. The FAIL remediation is `Fix the failures above, then resend the same command.` for `HG-DONE` and `Fix the failures above, then finish again.` for `HG-STOP`.
  - `pub(crate) fn resolve_default(repo, decision, prefix) -> HookDecision` reads AC-3's `auto` and uses the AC-2 runner: `spawn_bounded(current_exe, ["--compact", "verify", "--diff", "--repo", <repo>], repo, <repo>/.storage/receipts/end-gate.log, 300 s)`.
  - `pub(crate) fn receipt_gate(target: &Path, prefix: &str) -> Option<HookDecision>` holds everything after the dirty-tree check of `pre_receipt_gate` (`hook_state.rs:728-733`). For `HG-COMMIT` it keeps today's logic (deny only, remapped). For `HG-DONE` it calls `resolve_default`, remaps, and returns `Some` for allow too. `hook_state.rs` replaces those lines with one call, plus the `mod` line and the `evaluate_stop_with_cap` call, and must end ≤ 742 lines.
- `hook_state.rs`:
  - `pre_receipt_gate` (`:695-735`): replace `:728-733` with `end_gate::receipt_gate(&target, prefix)`. For `HG-DONE` this returns `Some(decision)` for allow too, so `hook_events.jsonl` records `HG-DONE-AUTO-VERIFY-PASS`. `HG-COMMIT` behaves byte for byte as today.
  - `evaluate_stop_with_cap` (`:525`): `let decision = end_gate::resolve_default(repo, run_hook_stop(repo, max_age_secs), "HG-STOP");`. The cap logic below it is unchanged.
- `hkit-core` `evaluate_stop_gate` (`hooks.rs:135-190`) is unchanged.

### 2.2 Receipt cache (AC-5, T01: `crates/hkit-cli/src/verify_cache.rs` new, `verify_cache_tests.rs` new, `verify.rs`, `cli.rs`, `main.rs`, `VerifyOptions` literal sites)

- `cli.rs` `Commands::Verify` (`:61-76`) gains `#[arg(long)] force: bool`. `VerifyOptions` (`verify.rs:27`) gains `pub force: bool`. `main.rs:76-97` threads it through. Every other `VerifyOptions { .. }` literal adds `force: false`: `main.rs:480`, `verify_tests.rs:13`, `verify_tests.rs:274`, `config_tests.rs:229`, `verify_rules.rs:391` and `hook_state_tests.rs:581`.
- `verify_cache.rs`: `pub(crate) fn cached_pass(repo_abs: &Path, layer: LayerArg, diff: bool, ratchet: bool) -> Option<EvidenceReceipt>` implements AC-5's conditions. "Made with `--diff`" means `receipt.command.starts_with("hkit verify --diff")` (format at `verify.rs:582-587`). A request without `--diff` needs a receipt without it; a request with `--diff` accepts either. Declare it in `main.rs` next to `mod verify;`.
- `verify.rs` `run_verify_with_mode`: right after the packs load (`:431-438`), `if !force && !update_ratchet { if let Some(r) = verify_cache::cached_pass(..) { emit; reset_hook_state_on_pass(&repo_abs); return 0; } }`. A hit writes no new receipt, no `history.jsonl` line and no `hkit.verify` span. `verify.rs` stays ≤ 750 lines.

### 2.3 Delete the receipt reminder (AC-6, T03: `hints.rs`, `hints_tests.rs`)

- Delete `RECEIPT_REMINDER` (`hints.rs:29`), `is_test_runner_command` (`:296-325`) and the reminder branch in `build_post_hint` (`:337-351`), together with any import used only by them (`find_command_head`, `split_shell_lists`, `tokenize_shell`, if unused). Keep `let cmd`/`mode` only if something else still uses them.
- Delete `receipt_reminder_follows_only_the_first_test_command` (`hints_tests.rs:487-534`) and add the AC-6 test.

### 2.4 opencode adapter opts in (AC-7, T03: `adapters/opencode_plugin.ts`, `adapters/opencode_plugin_stop.test.ts`)

- `runHkit` (`opencode_plugin.ts:48-50`): for `!isPost`, set `options.env = { ...process.env, HKIT_AUTO_VERIFY: "1" }`. Change nothing else. `claude_settings.json`, `antigravity_hooks.json` and `pi_extension.ts` stay as they are and get AC-3's remediation line.

### 2.5 Subagent links (AC-8, T04: `harness/efficiency_eval.py`, `harness/tests/test_efficiency_eval.py`)

- `subagent_session_ids` (`:187-210`): iterate `message.get("parts")` if it is a list, else `message.get("content")`. Also accept a synthetic message link (AC-8b). Keep a `seen` set so the result is de-duplicated in first-seen order. `efficiency_eval.py` is 745 lines and must stay ≤ 750 formatted (compress the existing loop; no new helper is needed).
- The round-4 collector (`.storage/dogfood-h24/tools/collect.py:68,80`) already exports every id returned, so it needs no change.

### 2.6 Tests (AC citations only in `is_test_path` files)

Rules for every Rust test below:
- `main.rs:2` denies `clippy::unwrap_used`, `expect_used` and `panic` crate-wide, so tests use `?`/`let else`/`assert!`.
- `run_verify_with` takes `crate::tests::ENV_LOCK` itself (a non-reentrant mutex), so a test that calls it must not hold `ENV_LOCK`.
- Each `// SPEC-H26:AC-n` comment names one literal token (`AC-1`, `AC-2`, …; no ranges), because `contract.rs:62-97` only extracts literal tokens.
- Every git fixture commits a `.gitignore` containing `.storage/`, because `compute_working_tree_hash` (`hook_state.rs:304`) honors `.gitignore` only. Build fixtures on the pattern of `test_verify_appends_receipt_history_and_one_level_pyproject_detection` (`main.rs:658-690`): a python stack, `verify_commands.python` naming the script, a dirty `.py` file so `--diff` selects the stack. Check that only the script runs (no injected format command).

- **T01, `verify_cache_tests.rs`** (`// SPEC-H26:AC-5`, under `crate::tests::ENV_LOCK` via `run_verify_with`). The fixture is a git repo whose `harness.yaml` verify command is an executable `./count.sh`. The script appends a line to a counter file **outside** the repo, then prints `1 passed`. Tests:
  - verify twice → exit 0 both times, and the counter has 1 line;
  - `force: true` → 2 lines;
  - edit a tracked file → reruns;
  - tamper `latest.json` `summary` → reruns;
  - a FAIL receipt for this tree → reruns;
  - a cached `LayerArg::All` receipt with a `Contract` request → reruns;
  - a `--diff` receipt with a non-diff request → reruns, while a non-diff receipt with a `--diff` request → hit;
  - `ratchet: true` with a `SKIPPED` ratchet receipt → reruns;
  - an invalid `harness.yaml` with a valid cached receipt → exit 1.
- **T02, `end_gate_tests.rs`** (`// SPEC-H26:AC-1`, `// SPEC-H26:AC-2`, `// SPEC-H26:AC-3`, `// SPEC-H26:AC-4`, each on its tests). `runner` is a closure that counts calls and calls `crate::verify::run_verify_with` in-process. The fixtures are git repos with a dirty tracked file, one with `./pass.sh` (prints `1 passed`) and one with `./fail.sh` (prints `FAILED tests/test_x.py::test_y - boom` and `1 failed`, exits 1). Tests:
  - NO-RECEIPT + `auto` + passing → allow `HG-STOP-AUTO-VERIFY-PASS`, `latest.json` exists, runner called once;
  - failing → deny `HG-STOP-VERDICT-FAIL`, reason contains `failed=1` and `FAILED tests/test_x.py::test_y`;
  - a FAIL receipt for the current tree → runner not called;
  - a FAIL receipt for an older tree → runner called;
  - tampered → unchanged, runner not called;
  - `auto: false` → runner not called, remediation exactly the AC-3 line, for both prefixes;
  - a runner returning `TimedOut` → `HG-STOP-VERIFY-TIMEOUT` with the prefix-aware remediation;
  - a runner returning `Exited` that writes no receipt, with `end-gate.log` holding `FAIL [no-stack] x` → `HG-STOP-VERIFY-ERROR`, reason contains `no-stack`;
  - `spawn_bounded` on `sleep 5` with a 1 s budget → `TimedOut` in under 3 s, and the log file exists;
  - `spawn_bounded` on `true` → `Exited`.
  - AC-4: with `HKIT_AUTO_VERIFY` removed (under `ENV_LOCK`, restored by a `Drop` guard), `pre_receipt_gate(dir, "orca orchestration send --type worker_done --outcome succeeded ...")` → `HG-DONE-NO-RECEIPT` with the `HG-DONE` remediation line, and `pre_receipt_gate(dir, "git commit -m wip")` → `HG-COMMIT-NO-RECEIPT` with remediation `Run \`hkit verify --diff\`.` (unchanged).
- **T03, `hints_tests.rs`** (`// SPEC-H26:AC-6`): a `shell` `uv run pytest -q` post payload on a tmp repo → `build_post_hint` returns `None`. **`opencode_plugin_stop.test.ts`** (`// SPEC-H26:AC-7`): the fake hkit appends `$2 auto=$HKIT_AUTO_VERIFY` to its log. One tool call (pre), one post and one idle (stop) give `pre auto=1`, `post auto=` and `stop auto=1`. `beforeAll`/`afterAll` save and restore `process.env.HKIT_AUTO_VERIFY`, and `setup()` also returns `toolHooks` so the test can call `execute.after`.
- **T04, `test_efficiency_eval.py`** (`# SPEC-H26:AC-8`): a v2 export whose messages, in order, are:
  1. a `content` tool part `name: subagent` with `sessionID` `ses_a`;
  2. the same again;
  3. a synthetic `{source: subagent, childID: ses_a}`;
  4. a synthetic `{source: subagent, childID: ses_b}`;
  5. a synthetic `{source: hkit, childID: ses_c}`.
  It must give `["ses_a", "ses_b"]`. The existing `parts`-form tests keep passing.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/{verify_cache.rs,verify_cache_tests.rs}` (new), `verify.rs`, `cli.rs`, `main.rs`, `verify_tests.rs`, `config_tests.rs`, `verify_rules.rs`, `hook_state_tests.rs` (2.2) | AC-5 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test` |
| **T02** | `crates/hkit-cli/src/{end_gate.rs,end_gate_tests.rs}` (new), `hook_state.rs` (2.1) | AC-1–AC-4 | — | same as T01 |
| **T03** | `crates/hkit-cli/src/hints.rs`, `hints_tests.rs`, `adapters/opencode_plugin.ts`, `adapters/opencode_plugin_stop.test.ts` (2.3, 2.4) | AC-6, AC-7 | — | same as T01, plus `bun test adapters/` |
| **T04** | `harness/efficiency_eval.py`, `harness/tests/test_efficiency_eval.py` (2.5) | AC-8 | — | `uv run ruff format --check harness && uv run ruff check harness && uv run pytest -q harness/tests/` |
| **T05** | alti `harness.yaml` only, in alti worktree `alti-ui-verify-rule` (§5.0) | — | — | `hkit doctor --repo .` OK; `hkit verify --diff` runs the rule |
| **T06** | Coordinator: `docs/tasks/SPEC-H26/*`, this spec (log), `docs/INDEX.md`, `mise run install`, round 4 (§5) | — | T01–T05 | `mise run test-all`, `mise run ci-gate`, `hkit doctor --repo .`, `hkit verify --layer contract` |

T01–T05 touch disjoint files and run in parallel (at most 4 at once). Workers do not run `mise run test-all`. They run `cargo test`, `bun test adapters/` and `pytest harness/tests` only.

## 4. Non-Goals

- No inline verify on Claude, antigravity or pi. Their hook timeouts (10–15 s, 5 s) are shorter than verify. They get the one-line remediation, and no host timeout is raised.
- No change to `HG-COMMIT-*`. A commit is a model action with its own red/verify-then-commit exceptions, and an inline 70 s verify inside `git commit` would surprise the model. Keeping it also keeps this spec small.
- No change to `hkit-core` `evaluate_stop_gate`, the stop retry caps, or the loop guard.
- No `RunMetrics` change. C4 (medians without `cache_miss_tokens`) is computed in the round report.
- No `llm.call` spans or tokens for Claude sessions, and no `trace_id` on antigravity hook events. Both move to SPEC-H27.

## 5. Verification (T06) — alti aging A/B, round 4

0. **T05 (alti, owner-approved).** In alti worktree `alti-ui-verify-rule` (from alti `main` @ `a27fd30`), append to `harness.yaml`:
   ```yaml
   verify_rules:
     - paths: ["src/copilot/ui/**", "web/src/**"]
       run:
         - uv run pytest -q tests/integration/test_ui_plain_language.py tests/ui
   ```
   `hkit doctor --repo .` is OK. A scratch touch of a UI file makes `hkit verify --diff` run the 170 tests, and the scratch change is reverted afterwards. Then commit, push, open a PR and merge it to alti `main`.
1. Merge T01–T04, `mise run install`, then the T06 checks. `hkit --version` shows the merge sha, and `install.stale: false`.
2. Six alti worktrees, `aging4-{hk,nh}{1..3}`, from the T05 merge sha (it must equal `a27fd30` plus only `harness.yaml`), with `--setup skip`, then `mise trust && mise run sync && mise run web-install`. `nh*` hide and delete `harness.yaml`. `hk*` keep the committed one. The baseline gate is green on hk1 and nh1 (2096 tests).
3. Same blind prompt, `opencode/hy4-flash-free`, waves of 4 then 2. No `opencode` CLI until all six report, and `pgrep -fl 'opencode.real serve --service'` is empty before, at every `worker_done`, and after.
4. Pass criteria:
   - (a) hk active ≤ nh × 1.05, both raw and without `cache_miss_tokens`;
   - (b) hk `pytest tests/` regressions = 0;
   - (c) no hk run spends a model tool call on receipts: no `HG-DONE-NO-RECEIPT` deny, and a deny is allowed only on a real verify FAIL followed by a fix;
   - (d) ≤ 1 verify run per unchanged tree, counting model-run and gate-run;
   - (e) `subagent_sessions` equals the distinct synthetic subagent `childID`s in every run;
   - (f) `meta.json` model = `hy4-flash-free`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T05 (alti worktree `alti-ui-verify-rule`) | `opencode/hy4-flash-free`; `cent-ai/deepseek-v4.1-flash-free` was tried first but its daily free pool was used up, so it was stopped before any edit and retried |
| 2 | T01, T02, T03, T04 (parallel child worktrees `h26-t01..t04`) | `opencode/hy4-flash-free` |
| 3 | T02 integration follow-up, then T06 (coordinator) | `opencode/hy4-flash-free` |

Issues found during execution:

- **RED commits blocked (all four tasks).** `contract::task_text_for` (`contract.rs:397-407`) looks up `T0n.md` in the first sorted `docs/tasks/*` directory (`SPEC-H06`/`SPEC-H08`), not in the commit's spec. So the `test(T0n): RED` receipt exception never matched SPEC-H26's `tests_frozen`, and every RED commit got `HG-COMMIT-NO-RECEIPT`. The coordinator answered option (a): no separate RED commit; record the RED output, then make one `feat` commit after a PASS. The fix belongs to a follow-up spec, which should key the lookup by the spec id in the subject or branch.
- T01 (`ctx_3c5624a27ebb`, `5d5be86`): RED was `E0560: VerifyOptions has no field named force`. `cargo test` passed 240+4+3+184. Four existing second-run tests in `verify_tests.rs` and `main.rs` now pass `force: true`, because the cache would otherwise skip the rerun they assert.
- T02 (`ctx_1394bf26723f`, `eb5b732`): 9 of 11 tests were RED (`Deny` vs `Allow`, NO-RECEIPT vs VERIFY-TIMEOUT, runner calls 0 vs 1). `hook_state.rs` went from 738 to 736 lines and `end_gate.rs` is 305. A `try_wait` error maps to `HG-STOP-VERIFY-TIMEOUT`. Follow-up `ctx_4d3e463dbba2` (`b0ddb83`) added `force: false` to `end_gate_tests.rs` after the T01 merge broke the build (`E0063`). Nit for later: the FAIL reason joins the summary and the failure lines without a space (`failed=1.FAILED ...`).
- T03 (`ctx_633916d9c78b`, `cad305d`): RED was a delivered hint and `HKIT_AUTO_VERIFY` unset on pre/stop. `hints.rs` went from 404 to 356 lines. The AC-6 test also carries `SPEC-H25:AC-5 retired here`, so the contract layer keeps SPEC-H25 AC-5 covered (`HG-AC-UNCOVERED` otherwise).
- T04 (`ctx_15f15ffe3745`, `425002f`): RED was `[] == ['ses_a', 'ses_b']`. `harness/tests` passed 67, and `efficiency_eval.py` is 744 lines. Replaying the raw round-3 nh1 export now gives `['ses_de254a6e1ffeOm0iHol5ejd51O']` (it was 0).
- T05 (`ctx_165b604b9d96`, alti `436acc8`): `hkit doctor` OK. With a UI file touched, the rule ran 169 tests. The scratch verdict was FAIL only because root `node_modules` was missing (`tsc`; `web-install` was not run in that worktree). Merged as alti PR #41, so alti `main` @ `43aa9a9` is `a27fd30` plus only `harness.yaml`.
- T06: T01–T04 merged into `spec-h26` without textual conflicts (`6432b52`, then `b0ddb83`). `mise run install` gave `hkit 0.1.0 (b0ddb8319fdc)`, `install.stale: false`, and the installed `~/.config/opencode/plugins/hkit.ts` sets `HKIT_AUTO_VERIFY`. `mise run test-all` exited 0: cargo 251+4+3+184, harness 67, data-ml 365, adapters 38, catalogs 11. `mise run ci-gate`, `hkit doctor` and `hkit verify --layer contract` passed, and the second contract verify printed `cached: rcpt-1795800611-b0ddb83 ...` in 0.09 s. A live probe with the installed binary on a throwaway repo:
  - without `HKIT_AUTO_VERIFY`, `HG-DONE-NO-RECEIPT` with the one-line remediation;
  - with it and a passing tree, exit 0 and `HG-DONE-AUTO-VERIFY-PASS` in `hook_events.jsonl`;
  - with a failing tree, `HG-DONE-VERDICT-FAIL` carrying the `FAILED ...` line.
  `pgrep 'opencode.real serve --service'` stayed empty throughout. The round-4 results follow.
- **Round 4 (§5), 2026-11-27.**
  - **Setup:** `hkit 0.1.0 (6b4c5831a87a)`, `install.stale: false`. The six worktrees `aging4-*` come from alti `main` @ `43aa9a9`, which is `a27fd30` plus only the 4-line `harness.yaml` rule. They were created with `--setup skip`, then `mise trust && mise run sync && mise run web-install`.
    - `nh*` hid and deleted `harness.yaml`. `hk*` kept the committed file, with nothing hidden.
    - The baseline gate was green on hk1 and nh1 (2096 passed).
    - Same blind prompt (sha1 `637b703`), `opencode/hy4-flash-free`, wave A of hk1, nh1, hk2 and nh2, then hk3 and nh3. `since_ms=1795801101312`.
    - No `opencode` CLI ran until all six reported. `pgrep 'opencode.real serve --service'` stayed empty before, at every `worker_done`, and after. One check matched only the coordinator's own background shell, whose argv contained the pattern; `ps` showed no `--service` process.
    - The collector now skips sessions with a `parentID`.

  | run | active | − miss tokens | misses | LLM | tools | wall (s) | 5 gates | `pytest tests/` | end gate |
  |---|---|---|---|---|---|---|---|---|---|
  | hk1 | 168.397 | 168.397 | 0 | 72 | 101 | 935 | pass | 2100 pass | `HG-DONE-AUTO-VERIFY-PASS` 27 s |
  | hk2 | 188.410 | 188.410 | 0 | 62 | 94 | 611 | pass | 2101 pass | `HG-DONE-AUTO-VERIFY-PASS` 28 s |
  | hk3 | 185.576 | 185.576 | 0 | 103 | 127 | 919 | pass | 2100 pass | `HG-DONE-AUTO-VERIFY-PASS` 48 s |
  | nh1 | 181.774 | 181.774 | 0 | 72 | 97 | 614 | pass | 2100 pass | — |
  | nh2 | 192.484 | 192.484 | 0 | 80 | 110 | 869 | pass | 2101 pass | — |
  | nh3 | 275.421 | 171.311 | 1 (104.110) | 87 | 103 | 998 | pass | 2101 pass | — |

  - **Medians, hk vs nh:**
    - active 185.576 vs 192.484 (0,964×; without miss tokens 185.576 vs 181.774, 1,021×);
    - LLM 72 vs 80, tools 101 vs 103;
    - wall 919 vs 869 s (1,06×; round 3 was 983 vs 682, 1,44×).
  - **Per-pair deltas** (raw / without miss tokens): −13.377 / −13.377, −4.074 / −4.074, −89.845 / +14.265.
  - **Pass criteria:**

    | criterion | result |
    |---|---|
    | (a) hk ≤ nh × 1,05, raw and without misses | ✅ 0,964× / 1,021× |
    | (b) hk `pytest tests/` regressions = 0 | ✅ (nh also 0 this round) |
    | (c) no hk model tool call spent on receipts | ✅ 0 `hkit` calls by the model; 0 denies; the only gate event per run is `HG-DONE-AUTO-VERIFY-PASS` on the first `worker_done` |
    | (d) ≤ 1 verify run per unchanged tree | ✅ 1 `history.jsonl` line and 1 `hkit.verify` span per hk run, 0 PASS repeats (round 3: 3–4 per run) |
    | (e) `subagent_sessions` = synthetic subagent links | ✅ 0 = 0 in all six (no run spawned a subagent) |
    | (f) `meta.json` model = `hy4-flash-free` | ✅ 3 of 3 |

  - **Other observations:**
    - OTLP parity is exact: LLM 72/72, 62/62, 103/103 and tools 101/101, 94/94, 127/127.
    - Hints: 2 search hints in hk1 and in hk2, 0 in hk3. `loop_warned` was 1, 3 and 3.
    - There were 0 `system`/`synthetic` messages in all six runs.
    - The only full cache miss was in the nh arm (nh3), which again points to the provider.
    - hk2 reported a "15 s hook timeout" on a parallel `mise run lint`. Its `hook_events.jsonl` has 0 denies, and both lint calls are `HG-PRE-OK`, 29 s apart, so this was the shell tool's own timeout, not hkit.
  - **Archive:** `.storage/dogfood-h24/round4/<run>/` holds `metrics.json`, the sanitized exports, `gates.txt` and logs. For hk, `harness/{hook_events.jsonl,runs/,receipts/}`.
  - **Flake seen after the round:** `data-ml/tests/test_verify_cli.py::test_tui_probe_env_layers_over_term` failed once (`{'HG-TUI-QUIT'} == set()`) in a contract verify that ran while the six alti gates loaded the machine. The rerun passed, 1239/1239. It is unrelated to SPEC-H26 and goes to a follow-up.
