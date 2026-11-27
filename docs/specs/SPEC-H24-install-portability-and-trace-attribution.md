---
type: Spec
id: SPEC-H24
title: Install Portability and Trace Attribution
description: "The installed `hkit` no longer depends on the checkout it was compiled in: the Python `hkit-data` CLIs are installed as a `uv tool` next to `hkit`, `curate` runs the installed `hkit-medallion` when the repo has no `data-ml/`, `hkit --version` and `hkit doctor` name the build commit; agent shims pass their own agent name to `hkit run wrap`, `hkit.verify` spans carry the real verify duration, and `tool.call` spans use the canonical tool name."
rag_index: false
tags: [spec, install, portability, doctor, otel, traces, shims, dogfood]
related:
  - crates/hkit-cli/src/util.rs
  - crates/hkit-cli/src/curate.rs
  - crates/hkit-cli/src/cli.rs
  - crates/hkit-cli/src/config.rs
  - adapters/agent_shim.ts
  - crates/hkit-cli/src/verify_span.rs
  - crates/hkit-cli/src/tool_spans.rs
updated: 2026-11-27T19:00:00Z
horizon: V2
adrs: []
status: draft
acs:
  AC-1: "`data_ml_dir(repo)` returns `<repo>/data-ml` when it holds `pyproject.toml`, else the `HKIT_DATA_ML_DIR` directory when it holds `pyproject.toml` (an override without one returns `None`), else `None`: no compile-time path is consulted, so a tmp repo without `data-ml/` and with `HKIT_DATA_ML_DIR` unset returns `None`. `hkit curate --digest` on such a repo runs an `hkit-medallion` executable found next to `current_exe()` or on `PATH` with the arguments `run --project-name <p> --project-filter <p> --repo-dir <repo> --hkit-storage <repo>/.storage --out-dir <repo>/.storage/medallion` and reports `medallion: refreshed` on exit 0; with no executable either, it reports `skipped (hkit-data not installed)` or, when `gold/module_health.parquet` exists, `using existing Gold (hkit-data not installed)`."
  AC-2: "`hkit --version` prints `hkit <CARGO_PKG_VERSION> (<sha>)` where `<sha>` is the compile-time `HKIT_BUILD_SHA` or `unknown`; `hkit --format json doctor` has an `install` object with `build_sha` (same value), `data_ml_source` (`repo`, `env`, `installed` or `null`, by the AC-1 order) and `stale` (`true`/`false` only when the repo is an agent-harness checkout, i.e. holds both `crates/hkit-cli/Cargo.toml` and `data-ml/pyproject.toml`, and `build_sha` is not `unknown`: `build_sha != git describe --always --dirty --abbrev=12`; `null` otherwise). `install` never changes doctor's `status` or exit code."
  AC-3: "The agent shim rendered by `hkit install-user` for agent `<name>` invokes `hkit run wrap --agent <name> -- <real> <args>`, so the wrap `meta.json` `agent` is the shim's agent even when `ORCA_AGENT` names another one."
  AC-4: "`emit_verify_span` receives the verify start time: the `hkit.verify` span's `startTimeUnixNano` is that start and `endTimeUnixNano` the emit time, so a verify started 2 s before the emit yields `end - start >= 2_000_000_000`."
  AC-5: "`tool.call` spans set `code.function` to the canonical tool name (`NormalizedHookPayload.tool_name`, e.g. `shell` for a Claude `Bash` payload) and add `hkit.tool.raw_name` with the host's raw name when it is non-empty and differs."
---

# SPEC-H24 — Install Portability and Trace Attribution

> **Baseline:** `main` @ `b465175`. **Horizon:** V2. **Source:** owner's request on 2026-11-27 to make sure `main` was installed before an alti dogfood and to report its performance, traces and quality. The owner chose the `uv tool` install over a `~/.hkit` directory and asked for these bugs to be fixed before the dogfood. **Review (Gemini):** pending.

## 0. What was measured (2026-11-27, `main` @ `b465175`)

- `~/.local/bin/hkit` was compiled in the worktree `/Users/shibuka/orca/workspaces/agent-harness/ghostshark`, which had been deleted. Its strings matched a fresh build except for the embedded `CARGO_MANIFEST_DIR`, and `data_ml_dir` (`util.rs:89`) falls back to that path when the target repo has no `data-ml/`. That is exactly the alti case, so `curate --digest` on alti would have left Gold stale. The coordinator rebuilt and reinstalled `hkit` from `main`. A plain `cp` over the signed binary was SIGKILLed (exit 137); `rm` then `cp` worked.
- `hkit --version` printed `hkit 0.1.0`, so the installed commit could only be found by diffing binaries.
- 31 `wrap_*` runs: every `meta.json` and `orca.agent` said `opencode`, including 11 runs with model `claude-opus-5-5`. `adapters/agent_shim.ts:72` calls `hkit run wrap -- <real>` without `--agent`, and `run_wrap.rs:155` takes `ORCA_AGENT`, which Orca sets to `opencode` in Claude sessions too.
- All 43 `hkit.verify` spans last exactly 1 ms (`verify_span.rs:21-29` writes `end = now + 1 ms`), while `hkit verify --diff --ratchet --layer all` took 56.6 s.
- `tool.call` `code.function` mixes host spellings: `Bash` (158) next to `shell` (351), `Write` (13) next to `write` (33). `display_tool` (`tool_spans.rs:296`) prefers `raw_tool_name`.

## 1. Problem

1. The installed binary depends on a git checkout path at run time, so deleting a worktree or rebuilding elsewhere silently changes which Python `curate` runs, or turns the Medallion refresh off.
2. Nothing says which commit is installed, so "is `main` installed?" needs manual forensics.
3. Run, verify and tool spans misreport agent, duration and tool, so the dogfood with/without-harness comparison would aggregate wrong numbers.

## 2. Target Behavior

### 2.1 Python tools without a compile-time path (AC-1, `util.rs`, `curate.rs`)

- `util.rs` `data_ml_dir`: delete the `option_env!("CARGO_MANIFEST_DIR")` branch and update the doc comment. The order is `<repo>/data-ml`, then `HKIT_DATA_ML_DIR` (authoritative as today), then `None`.
- New `util.rs` `installed_py_tool(bin: &str) -> Option<PathBuf>`: `current_exe()`'s directory joined with `bin` when that file exists, else `crate::cli::find_in_path(bin)` (or the existing re-export). This is the order the dream dispatcher already uses (`main.rs:299`).
- `curate.rs` `refresh_medallion`: `Some(py_dir)` from `data_ml_dir` keeps today's `uv run hkit-medallion ...` in `py_dir`. Otherwise, if `installed_py_tool("hkit-medallion")` is `Some(bin)`, run `bin` with `medallion_args(..)[2..]` (the arguments after `run hkit-medallion`) in `repo` under the same `MEDALLION_BUDGET` with `run_cmd_bounded`, mapping the result as today. With neither, return `using existing Gold (hkit-data not installed)` when `gold/module_health.parquet` exists, else `skipped (hkit-data not installed)`.
- `HKIT_DATA_ML_DIR` set to a directory without `pyproject.toml` still returns `None` from `data_ml_dir`. `refresh_medallion` then still tries the installed tool, so the existing test sets `PATH` to an empty tmp dir to keep testing the "existing Gold" branch.

### 2.2 Build commit in `--version` and doctor (AC-2, `cli.rs`, `config.rs`, `mise.toml`)

- `cli.rs`: a `pub(crate) const BUILD_SHA: &str` from `option_env!("HKIT_BUILD_SHA")` (`unknown` when absent; a `const` `match` works), and the clap `version` attribute renders `<CARGO_PKG_VERSION> (<BUILD_SHA>)`. A `LazyLock<String>` or a `const` built with `concat!` is fine; no new dependency and no `build.rs`.
- `config.rs` `run_doctor_with_mode`: add `"install": {"build_sha", "data_ml_source", "stale"}` to the report, as AC-2 defines. `data_ml_source` is `repo` when `<repo>/data-ml` has `pyproject.toml`, `env` when `HKIT_DATA_ML_DIR` resolves, `installed` when `installed_py_tool("hkit-medallion")` is `Some`, else `null`. `stale` runs `git -C <repo> describe --always --dirty --abbrev=12` through the existing unwrapped command helper, and a failing `git` gives `null`. Doctor's `status`, `decision` and exit code ignore this object.
- `mise.toml`: new task `install` (description `Build hkit at HEAD and install it with hkit-data and the user adapters`):
  ```toml
  run = [
    "HKIT_BUILD_SHA=$(git describe --always --dirty --abbrev=12) cargo build --release -p hkit-cli",
    "rm -f ~/.local/bin/hkit && cp target/release/hkit ~/.local/bin/hkit",
    "uv tool install --reinstall ./data-ml",
    "hkit install-user",
  ]
  ```
  `rm -f` before `cp` avoids the macOS SIGKILL of section 0. `uv tool install` puts `hkit-medallion`, `hkit-dream`, `hkit-judge` and the other `[project.scripts]` in `~/.local/bin`, next to `hkit`.

### 2.3 Shim agent name (AC-3, `adapters/agent_shim.ts`, `agent_shim.rs`)

- `agent_shim.ts` last line of `main()`: `return run([HKIT, "run", "wrap", "--agent", "@AGENT_NAME@", "--", REAL, ...args])`. Update the header comment's step 5.
- `run_wrap.rs` is unchanged: an explicit `--agent` already wins over `ORCA_AGENT`.

### 2.4 Verify span duration (AC-4, `verify_span.rs`, `verify.rs`, `ptop.rs`)

- `append_otlp_span` gets `start_unix_nano: u128, end_unix_nano: u128` and writes them as given.
- `emit_verify_span` gets `started_unix_nano: u128` and passes it with the emit time as the end. `verify.rs` `run_verify_with_mode` records `SystemTime::now()` since `UNIX_EPOCH` in nanoseconds as its first statement and passes it. A small `pub(crate) fn now_unix_nanos() -> u128` in `verify_span.rs` serves both.
- `ptop.rs`: its `resource.profile` call passes `now` and `now + 1_000_000`, which keeps today's output.

### 2.5 Canonical tool names on spans (AC-5, `tool_spans.rs`)

- `base_attributes` callers pass `norm.tool_name` as `code.function`. When `display_tool(norm)` is non-empty and differs from `norm.tool_name`, push `attr_str("hkit.tool.raw_name", raw)`. Remove `display_tool` if unused. `tool_spans.rs` must stay <= 750 lines formatted.
- `harness/eval.py` (it already lowercases) and `data-ml/src/hkit_data/evidence.py` read `code.function` and need no change.

### 2.6 Tests

- T01: in `util.rs` tests, `// SPEC-H24:AC-1` `data_ml_dir` of a tmp repo without `data-ml/` and with `HKIT_DATA_ML_DIR` removed is `None` (under `ENV_LOCK`; RED today because the compile-time checkout resolves). In `curate.rs` tests, `// SPEC-H24:AC-1` covers a tmp repo with `project_name`, no `data-ml/`, `HKIT_DATA_ML_DIR` removed and `PATH` set to a tmp dir holding an executable `hkit-medallion` shell script that writes `"$@"` to a file and exits 0. It asserts `refresh_medallion` returns `refreshed` and that the recorded argv starts with `run --project-name`. The existing `test_refresh_medallion_reports_existing_gold_without_data_ml` sets `PATH` to an empty tmp dir and expects `using existing Gold (hkit-data not installed)`. In `config.rs` (or its test file), `// SPEC-H24:AC-2` runs doctor on a tmp git repo holding `crates/hkit-cli/Cargo.toml` and `data-ml/pyproject.toml` and asserts that `install.data_ml_source == "repo"`, `install.build_sha == BUILD_SHA`, and that `stale` is `null` when `BUILD_SHA == "unknown"` and a bool otherwise. A non-harness tmp repo gives `stale == null`. Restore `PATH` after every test that changes it.
- T02: `// SPEC-H24:AC-3` in `agent_shim.rs` tests asserts that the rendered `claude` shim contains `"--agent", "claude"` and no `@AGENT_NAME@`.
- T03: `// SPEC-H24:AC-4` in `verify_span.rs` tests calls `emit_verify_span` with `now_unix_nanos() - 2_000_000_000` and asserts `end - start >= 2_000_000_000`, adjusting the existing call. `// SPEC-H24:AC-5` in `tool_spans.rs` tests sends a Claude `Bash` pre payload and asserts `code.function == "shell"` and `hkit.tool.raw_name == "Bash"`; existing assertions on `code.function` follow the canonical name.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/util.rs`, `crates/hkit-cli/src/curate.rs`, `crates/hkit-cli/src/cli.rs`, `crates/hkit-cli/src/config.rs` (or `config_tests.rs`), `mise.toml` (2.1, 2.2) | AC-1, AC-2 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli`; every touched `.rs` <= 750 lines formatted |
| **T02** | `adapters/agent_shim.ts`, `crates/hkit-cli/src/agent_shim.rs` (2.3) | AC-3 | — | `cargo test -p hkit-cli agent_shim && bun test adapters/` |
| **T03** | `crates/hkit-cli/src/verify_span.rs`, `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/ptop.rs`, `crates/hkit-cli/src/tool_spans.rs` (2.4, 2.5) | AC-4, AC-5 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli`; `tool_spans.rs` <= 750 lines formatted |
| **T04** | Coordinator: `docs/tasks/SPEC-H24/*`, this spec (`status: active`, log), `docs/INDEX.md`; `mise run install`; section 5 | — | T01, T02, T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

T01, T02 and T03 touch disjoint files and run in parallel.

## 4. Non-Goals

- No `llm.call` spans or token usage for Claude sessions (it needs transcript reading at stop; later spec).
- No `trace_id` for antigravity hook events (P2 of the 2026-11-24 report; later spec).
- No change to `layers.rs` `uv run hkit-verify-etl` (ETL layer only, which alti does not use).
- No `~/.hkit` directory, install stamp file or self-update command: `uv tool` owns the Python install, and `mise run install` builds both halves from one commit.
- No rewrite of existing traces in `.storage/harness/runs`.

## 5. Verification (T04)

(1) `mise run install` from the merged `main`: `hkit --version` shows the `main` sha; `which hkit-medallion` is `~/.local/bin/hkit-medallion`. (2) `hkit --format json doctor --repo .`: `install.stale == false` and `data_ml_source == "repo"`. (3) In a tmp git repo with a `harness.yaml` (`project_name: probe`) and no `data-ml/`, `hkit curate --digest --repo <tmp>` reports `medallion: refreshed` with `HKIT_DATA_ML_DIR` unset. (4) `~/.local/bin/claude` contains `--agent", "claude`. (5) `mise run test-all`, `mise run ci-gate`, `hkit doctor --repo .` ok.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02, T03 | pending |
| 2 | T04 (coordinator) | — |
