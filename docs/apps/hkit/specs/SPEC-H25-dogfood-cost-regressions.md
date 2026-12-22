---
type: Spec
id: SPEC-H25
title: Dogfood Cost Regressions (hints, receipts, subagent metrics)
description: "Fixes the cost and measurement problems found by the SPEC-H24 alti aging A/B (round 2): edit hints are off by default, a one-time receipt reminder follows the first test command, run metrics include subagent sessions and count full prompt-cache misses, the contaminating `--live` collector is deleted, and the wrap `meta.json` gets the observed model instead of `unknown`."
rag_index: false
tags: [spec, dogfood, hints, receipts, metrics, cache, subagents, otel]
related:
  - crates/hkit-core/src/intel.rs
  - crates/hkit-cli/src/hints.rs
  - crates/hkit-cli/src/hints_tests.rs
  - crates/hkit-cli/src/run_wrap.rs
  - harness/efficiency_eval.py
  - harness/eval.py
  - harness/tests/test_efficiency_eval.py
created: 2026-11-27T18:00:00Z
updated: 2026-11-27T18:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`harness/efficiency_eval.py` has no `--live` option, no `_live_runs` and no `_disposable_alti_worktree`, and runs no `opencode` command: `main(['--live'])` exits 2 (argparse error), and the module source contains neither `_live_runs` nor the string `session export` (comments and docstrings included). `--evaluate-runs-dir <d>` reads one export per run directory, preferring `session_export.json` and else `session_export.sanitized.json`."
  AC-2: "`subagent_session_ids(export)` returns, in message order, the non-empty `state.metadata.sessionID` of every tool part named `subagent` or `task`. `metrics_from_opencode_export(export, trace, warnings, children)` adds every child export's assistant `llm_calls`, `tokens_input`/`output`/`reasoning`/`cache_read`, `tool_calls_total` and `tool_calls_failed` to the parent's, and sets `subagent_sessions = len(children)`; `children` defaults to empty and leaves today's numbers unchanged. `_runs_from_dir` passes the `*.json` files under `<run_dir>/subagents/` as `children`."
  AC-3: "`RunMetrics` gains `subagent_sessions`, `cache_miss_calls` and `cache_miss_tokens` (int, default 0). In each session (parent and every child separately), assistant message `n >= 1` is a cache miss when its `tokens.input >= 20000` and its `tokens.cache.read < 0.5 * (input + cache.read)` of message `n-1`; `cache_miss_calls` counts them and `cache_miss_tokens` sums their `tokens.input`."
  AC-4: "`hkit_core::hint_mode(None)` returns `HintMode::Search` (no edit hints by default); `both` returns `Both`, `edit` returns `Edit`, `search` returns `Search`, and any other value returns `Off`. With `HKIT_HINTS` unset, a post hook for an `edit` or `write` tool delivers no hint, and a `grep` with matches still does."
  AC-5: "With `HKIT_HINTS` not `off`, the first post hook in a session for a `shell` tool with a test-runner segment delivers exactly this hint: `hkit: worker_done and stop need a verification receipt for this tree. When your checks pass, run hkit verify --diff once before reporting.` A segment (from `hkit_core::shell_policy::split_shell_lists`, tokenized with `tokenize_shell`) is a test runner when, after `find_command_head` and after skipping a leading `uv run`, `npx` or `bunx`, its head is `pytest` or `vitest`, or its head and next token are `cargo test`, `bun test`, `npm test` or `pnpm test`, or its head is `mise` followed by `run test`. A second matching command in the same session delivers nothing, and a non-matching `shell` command (for example `rg pytest` or `git commit -m 'fix pytest'`) never delivers it."
  AC-7: "Every `opencode` CLI call that hkit makes passes `--standalone` as the first argument: `hkit route` model discovery runs `opencode --standalone models`, and `judge_cascade.default_system2_runner`, `vision_judge` live mode, `dream_loop.call_llm`, `harness/propose.py` and `harness/ab_test.py` run `<bin> --standalone run ...`. A fake `opencode` that records its argv sees `--standalone` first at each site."
  AC-6: "After the wrapped child exits, when `meta.json` `model` is `unknown`, `hkit run wrap` rewrites it with the most frequent `gen_ai.request.model` among the `llm.call` spans of the run's `trace.otlp.json`, ignoring empty values and `unknown` (ties go to the first seen), and leaves every other `meta.json` key unchanged. An explicit `--model`, `ORCA_AGENT_MODEL` or a model in the wrapped argv still wins, and a trace without `llm.call` spans keeps `unknown`."
---

# SPEC-H25 — Dogfood Cost Regressions

> **Baseline:** `main` @ `808abd0`. **Horizon:** V2. **Source:** the SPEC-H24 alti aging A/B, round 2 (2026-11-27). There were 3 runs with `hkit` and 3 without, all `opencode/hy4-flash-free`, on alti @ `a27fd30`. With the harness the median cost was +47% active tokens, and quality was a tie. The owner asked to fix everything that worsens the harness's tokens and metrics, then rerun the dogfood. The archived report and data are in `.storage/dogfood-h24/round2-report/REPORT.md` and `.storage/dogfood-h24/round2/`. **Review (Gemini):** r1 `ctx_1b75a5f32c55` FAIL, 2 P0, 3 P1, 4 P2. The P0s: `test_eval_pipeline.py:505-521` asserts exactly 37 `RunMetrics` fields (T01 now owns it and the direction sets), and `session export` also appears in `efficiency_eval.py` lines 11, 165 and 201. The P1s: `HKIT_HINTS` tests need `ENV_LOCK` plus a restoring guard; AC-6 must stream concatenated OTLP with `serde_json::Deserializer`, ignore `unknown` and break ties by first seen; the three new schema fields stay optional. The P2s: `_runs_from_dir` skips `subagents/` dirs, AC-4 also tests `write` and `grep`, AC-5 matches command heads instead of substrings, and T03 drives a real `sh -c` child first. The report is `.storage/handoff/spec-h25-review-r1.md`, and all findings are applied. No r2 (memory `spec-review-loop-cap`: narrow findings).

## 0. What was measured (round 2, contamination-free)

| run | active tokens (top-level) | + subagents | full cache misses | LLM | tools | `pytest tests/` |
|---|---|---|---|---|---|---|
| hk1 | 309.930 | — | 1 (110.825 input) | 109 | 113 | pass |
| hk2 | 326.760 | — | 1 (125.338 input) | 70 | 104 | pass |
| hk3 | 205.126 | **+~211k** (2 children, 26 LLM calls) | 0 | 76 (+26) | 91 (+106) | 1 fail |
| nh1 | 221.269 | — | 0 | 65 | 84 | 1 fail |
| nh2 | 161.414 | — | 0 | 70 | 87 | pass |
| nh3 | 210.604 | — | 0 | 88 | 107 | pass |

1. **Full prompt-cache misses (2 of 3 hk runs, 0 of 3 nh).** In hk1 (#58) and hk2 (#35), a single call re-sent the whole context uncached: `cache.read` fell from ~112k/125k to 2.8k/1.8k, and the call before had no time gap (≤ 10 ms). Without those two calls, hk1 is 199k and hk2 is 201k, which puts the hk median at 201k vs nh 211k.
   - In both cases the previous tool result was an `edit` carrying an edit hint (a second content part, `opencode_plugin.ts:429`).
   - 17 other hinted results caused no miss, so the cause is not proven. Still, 2 of 2 misses following an edit hint has odds of about 1% under independence.
2. **Edit hints are noise on this task.** hk1 and hk2 each got 5 edit and 1 write hints, and hk3 got 3 and 1. They list co-change or route partners unrelated to the work:
   - after editing `app.py`: `common/tracing.py (cochange x2)` and `harness/scripts/ui_smoke.py (uses /conversations)`;
   - after writing a test file: `altpay/router.py (declares POST /altpay/emails)`.
   No run acted on one. Search hints (hk3: 6 on `grep`) do point at match locations.
3. **The receipt gate always fired at `worker_done` (3 of 3).** It cost 2–5 extra tool calls and 32–51 s per run, with `hkit --help` and `hkit verify --help` discovery in hk1 and hk3. No model ran `hkit verify` on its own.
4. **Subagent sessions are invisible to the metrics.** hk3's two `subagent` calls created child sessions (`parentID` = hk3). They held 26 LLM calls and ~211k active tokens, and OTLP saw them (197 tool spans vs 91 top-level). `metrics_from_opencode_export` and the collector read only the top-level export. The parent export links each child through the tool part's `state.metadata.sessionID` (probed with `opencode --standalone session export` after all runs ended).
5. **`efficiency_eval.py --live` runs `opencode session export` without `--standalone`** (`_live_runs`, line 650). Round 1 showed that a non-standalone opencode CLI injects messages into every live session. Nothing calls `--live` (no `mise` task, no test). It is also 748 of the 750 allowed lines.
6. **`meta.json` says `model: "unknown"`** for all 3 opencode/ACP wraps (`run_wrap.rs:162-170`), while every `llm.call` span carries `gen_ai.request.model: hy4-flash-free`.

7. **hkit itself starts the contaminating service (found during execution, 2026-11-27 12:09).** A detached `opencode serve --service` started with the T01 worker's `ORCA_AGENT_SESSION_ID`. The T01 process then sent T02's `worker_done`, which Orca rejected with `worker_identity_changed`, the round-1 symptom. Reproduced by the coordinator: `mise run test-all` restarted the service from `data-ml/tests/test_verify_ui.py::TestPixelDiff::test_changed_bbox_maps_to_dom_selector`. `vision_judge._resolve_vision_model` calls `hkit route --pool vision_judge`, and `route.rs:547` `discover_models_with_cache` runs `opencode models` without `--standalone` whenever `.storage/route_cache.json` is missing or stale (always, in a tmp repo). `opencode --standalone models` lists the same models and starts no service (checked). Five more sites run `opencode run` without it: `judge_cascade.py:306`, `vision_judge.py:214`, `dream_loop.py:240`, `propose.py:160` and `ab_test.py:218`.

## 1. Problem

The harness's default intervention (edit hints and a late receipt gate) adds tool calls and likely busts the prompt cache, with no quality gain. Meanwhile the measurement undercounts subagent cost and has no cache-miss signal, so the next A/B could not tell which fix worked.

## 2. Target Behavior

### 2.1 Delete the contaminating live collector (AC-1, T01: `harness/efficiency_eval.py`)

- Delete `_disposable_alti_worktree`, `_live_runs`, the `--live`, `--alti-repo` and `--base-commit` arguments, and the `elif args.live` branch. Drop imports that become unused (`contextmanager`, `Iterator`, `tempfile`, `shutil`, `subprocess` if nothing else uses them).
- Reword every remaining `session export` in the file (module docstring lines 11 and 16, the section banner at line 165 and the `metrics_from_opencode_export` docstring at line 201), for example to `export JSON do OpenCode`. The `--evaluate-runs-dir` and `--export` inputs stay, documented as files exported after all runs ended, with `opencode --standalone`.
- `_runs_from_dir`: today it globs `**/session_export.json`. Instead, take each directory containing `session_export.json` or `session_export.sanitized.json`, skipping any directory named `subagents`. Read the former when both exist, and process directories in sorted order.

### 2.2 Subagent sessions and cache misses in `RunMetrics` (AC-2, AC-3, T01: `harness/eval.py`, `harness/efficiency_eval.py`)

- `harness/eval.py` `RunMetrics`: append `subagent_sessions: int = 0`, `cache_miss_calls: int = 0`, `cache_miss_tokens: int = 0` after `hints_edit`. Add `cache_miss_calls` and `cache_miss_tokens` to `LOWER_IS_BETTER_METRICS` and `subagent_sessions` to `INFORMATIONAL_METRICS` (`eval.py:80-121`). In `harness/tests/test_eval_pipeline.py:505-521`, change the `37` in the assertions and the docstring to `40`.
- `schemas/efficiency_baseline.schema.json` `$defs.arm` is closed (`additionalProperties: false`). Add the three fields to `$defs.arm.properties` as `{"type": ["integer", "null"]}` and **not** to `required`, because `harness/golden/alti_efficiency_baseline.json` lacks them and is not rebased.
- `efficiency_eval.py`:
  - New `subagent_session_ids(export_data) -> list[str]`, as AC-2 defines.
  - Fold the per-message loop of `metrics_from_opencode_export` into one private helper. It takes one export's `messages` and returns the counters plus that session's cache-miss count and tokens (AC-3 rule). Call it for the parent and for each child. `explore_before_edit`, the read counts and the latencies come from the parent only.
  - `metrics_from_opencode_export(export_data, trace_metrics=None, hint_warnings_data=None, children: Iterable[dict[str, Any]] = ())` takes parsed child exports and sums them as AC-2 says.
  - `_runs_from_dir` reads `<run_dir>/subagents/*.json` (sorted) as `children` when `(run_dir / "subagents").is_dir()`.
- Net size: deleting §2.1 must keep the file ≤ 750 formatted lines.

### 2.3 Edit hints off by default (AC-4, T02: `crates/hkit-core/src/intel.rs`)

- `hint_mode`: `None` maps to `HintMode::Search`; `Some("both")` maps to `Both`. Update its doc comment and any doc naming `both` as the default (`rg -n 'HKIT_HINTS' docs crates adapters`).
- Existing tests that rely on edit hints with `HKIT_HINTS` unset (`hints_tests.rs:92-256`, and `intel.rs:336` for the default) set `HKIT_HINTS=both`. They keep their assertions.
- **Env discipline in `hints_tests.rs`.** Every test that calls `build_post_hint` or `run_hook_post` holds `crate::tests::ENV_LOCK`, including `read_and_shell_tools_never_consume_edit_hint_slots` (54-77) and `broad_root_grep_is_skipped_from_search_hints` (388-411). It takes the lock with `lock().unwrap_or_else(|e| e.into_inner())`, because `hints.rs` and `hints_tests.rs` `deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)`. A test that sets or removes `HKIT_HINTS` restores the previous value with a small `Drop` guard defined once in `hints_tests.rs`.

### 2.4 Receipt reminder after the first test command (AC-5, T02: `crates/hkit-cli/src/hints.rs`)

- In `build_post_hint`, before today's "neither search nor edit" early return: when `mode != HintMode::Off`, the canonical tool is `shell`, and the command (`crate::hook_state::extract_pre_command(None, Some(payload))`) has a test-runner segment as AC-5 defines (use `hkit_core::shell_policy::{split_shell_lists, tokenize_shell, find_command_head}`, no substring match), build the fixed AC-5 text.
  - Deliver it through `claim(repo, &session, "receipt-reminder", text.len(), false)`, so it is once per session and counts against `MAX_SESSION_HINTS`.
  - Return `HintDelivery { kind: "receipt", paths: vec![] , .. }`, with `id` as today (blake3 of the text, 12 hex).
- It does not check for an existing receipt (that would hash the tree on every shell call), and it does not change `HG-DONE-NO-RECEIPT` or `HG-STOP-NO-RECEIPT`.

### 2.5 Observed model in `meta.json` (AC-6, T03: `crates/hkit-cli/src/run_wrap.rs`)

- After the child process exits and before the wrap returns: when `model_str == "unknown"`, read `trace.otlp.json` and stream it with `serde_json::Deserializer::from_str(&raw).into_iter::<serde_json::Value>()`, which handles both JSONL and concatenated multi-line objects. Do **not** use `tool_spans::read_otlp_jsonl` (`crates/hkit-cli/src/tool_spans.rs`), which aborts on a multi-line object. Collect `llm.call` spans' `gen_ai.request.model`, skipping empty and `unknown`, and count them in a `Vec<(String, usize)>` in first-seen order, so the first maximum wins a tie (no `HashMap` + `max_by_key`). Take the winner, re-read `meta.json`, set `model`, and write it back pretty-printed. Failures are silent (keep `unknown`); the wrap exit code is the child's, as today.
- Move `run_wrap.rs`'s inline `mod tests` to a new `crates/hkit-cli/src/run_wrap_tests.rs`, wired with `#[cfg(test)] #[path = "run_wrap_tests.rs"] mod tests;`, without changing those tests.

### 2.7 `--standalone` on every opencode CLI call (AC-7, T05: `route.rs`; T06: Python sites)

- T05, `route.rs:547`: `run_cmd_unwrapped_in(repo, "opencode", &["--standalone", "models"])`. Move `route.rs`'s inline `mod tests` (line 634 on) to a new `crates/hkit-cli/src/route_tests.rs`, wired with `#[cfg(test)] #[path = "route_tests.rs"] mod tests;`, without changing those tests.
- T06: insert `"--standalone"` right after the binary in `judge_cascade.py:306`, `vision_judge.py:214`, `dream_loop.py:240` (the `binary` argv), `harness/propose.py:160` and `harness/ab_test.py:218`. Nothing else changes (`HKIT_NO_WRAP`, `HKIT_OPENCODE_BIN`, flags).

### 2.6 Tests (AC citations only in `is_test_path` files)

- **T01, `harness/tests/test_efficiency_eval.py`.**
  - `# SPEC-H25:AC-1`: `main(["--live"])` raises `SystemExit` with code 2; neither `"session export"` nor `"_live_runs"` is in `Path(efficiency_eval.__file__).read_text()`. A tmp runs dir with one `session_export.sanitized.json` (plus a `subagents/` dir holding one child) yields one run with `subagent_sessions == 1`.
  - `# SPEC-H25:AC-2`: a parent export with one `subagent` tool part whose `state.metadata.sessionID` is `ses_child`, plus a child export with 2 assistant messages (input 100 and 200), gives `subagent_session_ids == ["ses_child"]`. With `children=[child]`, `llm_calls` is parent + 2, `tokens_input` is parent + 300 and `subagent_sessions == 1`; without children the numbers equal today's.
  - `# SPEC-H25:AC-3`: a session whose assistant messages have `(input, cache.read)` = `(12000, 1000)`, `(1000, 110000)`, `(110000, 2800)`, `(700, 113000)` gives `cache_miss_calls == 1` and `cache_miss_tokens == 110000`. A session `(12000, 1000)`, `(22000, 20000)` gives 0: new content on a growing prefix is not a miss.
- **T02, `crates/hkit-cli/src/hints_tests.rs`.**
  - `// SPEC-H25:AC-4`: `hint_mode` for `None`, `both`, `edit`, `search` and `bogus`. With `HKIT_HINTS` removed under the env lock, `edit` and `write` post payloads on a tmp repo return `None` from `build_post_hint`, and a `grep` post payload with matches returns `Some` with kind `search`.
  - `// SPEC-H25:AC-5`: on one session, `shell` `uv run pytest -q tests/` returns the exact AC-5 text with kind `receipt`, a second `cargo test` returns `None`. On fresh sessions, `ls -la`, `rg pytest src/` and `git commit -m 'fix pytest'` return `None`, `cd web && npx vitest run` and `mise run test` return the reminder, and `HKIT_HINTS=off` with `pytest` returns `None`.
- **T03, `crates/hkit-cli/src/run_wrap_tests.rs`.** `// SPEC-H25:AC-6`: a fake child writes two `llm.call` spans with `gen_ai.request.model` = `hy4-flash-free` and one with `other` into the `trace.otlp.json` it gets through `HKIT_OTEL_JSONL`/the env the wrap injects. With no `--model`, `ORCA_AGENT_MODEL` removed and no model in argv, `meta.json` `model` ends as `hy4-flash-free`, and `run_id`/`trace_id` are unchanged. With `--model x/y`, it stays `x/y`. The primary test drives `run_wrap` with a `sh -c` child that appends the spans to `$HKIT_OTEL_JSONL`, under `crate::tests::ENV_LOCK`, and restores `ORCA_AGENT_SESSION_ID`, `ORCA_AGENT_MODEL`, `ORCA_AGENT` and `ORCA_WORKSPACE_ID` afterwards (as `run_tests.rs:246-255` does). Unit tests of the extracted `fn observed_model(trace: &Path) -> Option<String>` cover a tie (first seen wins), `unknown` spans outnumbering a real one (the real one wins), a pretty-printed multi-line OTLP object, and a trace with no `llm.call` spans (`None`).

- **T05, `crates/hkit-cli/src/route_tests.rs`.** `// SPEC-H25:AC-7`: under `crate::tests::ENV_LOCK`, set `HOME` to a tmp dir holding an executable `<home>/.opencode/bin/opencode` that writes `"$@"` to a file and prints `cent-ai/probe-free`. `enhanced_path()` (`util.rs:180`) puts `$HOME/.opencode/bin` first, so the fake wins over any real `opencode`. Restore `HOME` afterwards. `discover_models_with_cache(<tmp repo without .storage>)` must record argv `--standalone models` and return a model whose slug is `cent-ai/probe-free`.
- **T06.** `# SPEC-H25:AC-7`, one test per site with the site's existing fake-binary mechanism: `HKIT_OPENCODE_BIN` for `dream_loop`, `propose` and `ab_test` (as `harness/tests/test_self_improve.py` does), and a fake `opencode` first on `PATH` (monkeypatch) for `judge_cascade.default_system2_runner` and the `vision_judge` live call. Each fake records its argv, and each test asserts `argv[0] == "--standalone"` and `argv[1] == "run"`. Put them in `data-ml/tests/test_judge_cascade.py`, `data-ml/tests/test_dream.py`, `data-ml/tests/test_verify_ui.py` (vision judge) and `harness/tests/test_self_improve.py`.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `harness/efficiency_eval.py`, `harness/eval.py`, `harness/tests/test_efficiency_eval.py`, `harness/tests/test_eval_pipeline.py`, `schemas/efficiency_baseline.schema.json` (2.1, 2.2) | AC-1, AC-2, AC-3 | — | `uv run ruff format --check harness && uv run ruff check harness && uv run pytest -q harness/tests/`; `efficiency_eval.py` and `eval.py` ≤ 750 lines formatted |
| **T02** | `crates/hkit-core/src/intel.rs`, `crates/hkit-cli/src/hints.rs`, `crates/hkit-cli/src/hints_tests.rs`, docs naming the `HKIT_HINTS` default (2.3, 2.4) | AC-4, AC-5 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test` |
| **T03** | `crates/hkit-cli/src/run_wrap.rs`, `crates/hkit-cli/src/run_wrap_tests.rs` (new) (2.5) | AC-6 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli` |
| **T04** | Coordinator: `docs/tasks/SPEC-H25/*`, this spec (`status: active`, log), `docs/INDEX.md`; `mise run install`; the round-3 collector (`.storage/dogfood-h24/tools/collect.py`) exports `subagent_session_ids` children into `<run>/subagents/`; section 5 | — | T01–T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

| **T05** | `crates/hkit-cli/src/route.rs`, `crates/hkit-cli/src/route_tests.rs` (new) (2.7) | AC-7 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli` |
| **T06** | `data-ml/src/hkit_data/{judge_cascade,vision_judge,dream_loop}.py`, `harness/propose.py`, `harness/ab_test.py`, `data-ml/tests/{test_judge_cascade,test_dream,test_verify_ui}.py`, `harness/tests/test_self_improve.py` (2.7) | AC-7 | — | `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q`, then from the root `uv run ruff format --check harness && uv run ruff check harness && uv run pytest -q harness/tests/` |

T01, T02 and T03 touch disjoint files and run in parallel. T05 and T06 were added after the T01 incident (section 0 item 7) and also run in parallel. **Workers must not run `mise run test-all` or the `data-ml` suite before T05 is merged and installed**, because it would restart the service.

## 4. Non-Goals

- No change to how `opencode_plugin.ts` appends hints (a new content part vs a string append). The cache-miss link is a hypothesis; round 3 measures it with AC-3 before touching the plugin.
- No change to `HG-DONE-NO-RECEIPT`, `HG-STOP-NO-RECEIPT`, the loop guard or the context budget.
- No alti commit. Round 3 adds the alti verify rules from section 5 in the hk worktrees only, uncommitted and hidden with `skip-worktree`, as `nh*` hides `harness.yaml`.
- No `llm.call` or tokens for Claude sessions, and no antigravity hook `trace_id` (SPEC-H24 Non-Goals). They go in SPEC-H26.
- No rebase of `harness/golden/alti_efficiency_baseline.json`.

## 5. Verification (T04) — alti aging A/B, round 3

1. `mise run install` from the merged `main`: `hkit --version` shows its sha, and `hkit doctor` reports `install.stale: false`.
2. Six new alti worktrees from `a27fd30` (`aging3-hk1..3`, `aging3-nh1..3`), with setup `mise run sync && mise run web-install`. Then:
   - `nh*` delete `harness.yaml` with `skip-worktree`, as in round 2;
   - `hk*` add this to `harness.yaml`, also hidden with `skip-worktree`, so the receipt covers the cross-cutting UI test that round 2 missed:
     ```yaml
     verify_rules:
       - paths: ["src/copilot/ui/**", "web/src/**"]
         run:
           - uv run pytest -q tests/integration/test_ui_plain_language.py tests/ui
     ```
   - The baseline gate is green on one hk and one nh.
3. Same blind prompt and model, paired waves, and no `opencode` CLI until all six report (memory `dogfood-no-opencode-cli-during-runs`). Run `gate.sh` and `pytest tests/` on each, then the updated collector.
4. Pass criteria vs round 2, judged on medians including subagents:
   - hk active tokens ≤ nh active tokens × 1.05;
   - `cache_miss_calls` = 0 in at least 2 of 3 hk runs;
   - tool calls after `HG-DONE-NO-RECEIPT` ≤ 1 per run, or no deny at all;
   - `meta.json` `model` = `hy4-flash-free`;
   - hk regressions in `pytest tests/` = 0.
5. `mise run test-all`, `mise run ci-gate` and `hkit doctor --repo .` pass.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02, T03 (parallel child worktrees `h25-t01..t03`) | `opencode/hy4-flash-free` (`cent-ai/deepseek-v4.1-flash-free` first: daily free pool used up, stopped before any edit) |
| 2 | T05, then T06 after T05 was merged and installed (`h25-t05`, `h25-t06`) | `opencode/hy4-flash-free` |
| 3 | T04 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_ee1c0ca760fe`, `64b3614`): as specified. RED: sanitized export unread (`0 == 1`), no `subagent_session_ids`, no `cache_miss_calls`. `harness/tests` 64 passed. Replaying the round-2 exports gives `cache_miss_calls` 1/1/0/0/0/0 with 110825 and 125338 tokens, which matches section 0. `efficiency_eval.py` is 745 lines, `eval.py` 747. This worker's commit gate started `opencode serve --service` (section 0 item 7), and its process then sent T02's `worker_done`; Orca rejected that with `worker_identity_changed`.
- T02 (`ctx_5a93ee553912`, `02c74cc` + `0b3e486` refactor): RED was `left: Both right: Search` and `left: None` for the reminder. `cargo test` passed 414. The live coordinator session received the AC-5 reminder after its first `pytest`.
- T03 (`ctx_9eb25a1ee1b0`, `83992e3`): RED was `None` vs `Some("a/model")` and `unknown` vs `hy4-flash-free`. `cargo test -p hkit-cli` passed 234.
- T05 (`ctx_d38b7be571b8`, `c784435`): RED was `["models"]` vs `["--standalone","models"]`. `route.rs` went from 659 to 635 lines.
- T06 (`ctx_5c028e293d59`, `379ad79`): RED at all five sites. data-ml passed 365, harness 66.
- T04: all five branches merged without conflicts (`d5cda43`). `mise run install` gave `hkit 0.1.0 (d5cda433b93b)`. `mise run test-all` exited 0: cargo 230 + 4 + 3 + 184, harness 66, data-ml 365. `mise run ci-gate`, `cargo fmt`/clippy and `hkit doctor` passed. `pgrep 'opencode.real serve --service'` stayed empty through `test-all`; the same run had started the service before T05/T06. Section 5 results follow.
- **Round 3 (section 5), 2026-11-27.**
  - **Setup:** `hkit 0.1.0 (9d14b0c2f4a4)`, `install.stale: false`. Six worktrees `aging3-*` from alti `a27fd30`, with deps from `mise run sync && mise run web-install`; Orca setup was skipped because the project setup script is still `make harness-install`. The hk arm added the UI `verify_rules` and the nh arm dropped `harness.yaml`, both hidden with `skip-worktree`. The baseline gate was green on hk1 and nh1 (2096 tests in `pytest tests/`). Same blind prompt and `opencode/hy4-flash-free`, paired waves, `since_ms=1795794081589`. No `opencode` CLI ran until all six reported, and `pgrep 'opencode.real serve --service'` stayed empty throughout.
  - **Contamination check:** 0 `system` messages everywhere. nh1 has 1 `synthetic` message at 25 s, with no harness and no service; its origin is unknown.

  | run | active | cache misses (tokens) | subagents | LLM | tools | wall (s) | 5 gates | `pytest tests/` |
  |---|---|---|---|---|---|---|---|---|
  | hk1 | 189.566 | 0 | 0 | 72 | 102 | 573 | pass | 2101 pass |
  | hk2 | 303.335 | 1 (108.419) | 0 | 101 | 127 | 1185 | pass | 2101 pass |
  | hk3 | 178.540 | 0 | 0 | 79 | 99 | 983 | pass | 2102 pass |
  | nh1 | 519.875 | 2 (281.695) | 0 | 89 | 114 | 629 | pass | **1 fail** (`test_g4_16`, jargon) |
  | nh2 | 189.378 | 0 | 0 | 69 | 99 | 682 | pass | 2100 pass |
  | nh3 | 194.074 | 0 | 0 | 93 | 119 | 710 | pass | 2100 pass |

  - **Medians, hk vs nh:**
    - active tokens 189.566 vs 194.074 (0,977×; round 2 was 1,47×);
    - LLM calls 79 vs 89, tools 102 vs 114, explore-before-edit 27 vs 42;
    - wall 983 vs 682 s (hk2 iterated on a failing receipt).
  - **Pass criteria:**

    | criterion | result |
    |---|---|
    | (a) hk ≤ nh × 1,05 | ✅ 0,977× |
    | (b) `cache_miss_calls` = 0 in ≥ 2 of 3 hk | ✅ hk1 and hk3 |
    | (c) ≤ 1 call after `HG-DONE-NO-RECEIPT`, or no deny | ⚠️ 2 of 3 |
    | (d) `meta.json` `model` = `hy4-flash-free` | ✅ 3 of 3 |
    | (e) hk regressions in `pytest tests/` = 0 | ✅ |

    For (c): hk1 and hk2 ran `hkit verify --diff` on their own after the AC-5 reminder and were never denied. hk3 got the reminder but was still denied once, then spent 4 calls and 66 s (`skill`, `hkit verify --help`, verify, resend).
  - **Effects:**
    - The UI `verify_rules` receipt (170 tests) returned FAIL first in hk1 and hk2, both on the jargon rule that round 2 missed. Both models fixed it before reporting, and hk regressions fell from 1 of 3 (round 2) to 0 of 3, while nh1 regressed again.
    - Hints delivered: hk1 1 (reminder), hk2 3 (reminder + 2 search), hk3 1. `loop_warned` was 2 per run.
    - OTLP parity is exact: LLM 72/72, 101/101, 79/79 and tools 102/102, 127/127, 99/99.
  - **Finding:** full cache misses also hit the no-harness arm (nh1: 2 calls, 281.695 tokens). They are provider-side, not caused by hints, so the `opencode_plugin.ts` hint-append change in section 4 is not needed.
