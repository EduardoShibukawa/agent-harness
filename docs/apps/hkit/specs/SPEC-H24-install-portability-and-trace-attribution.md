---
type: Spec
id: SPEC-H24
title: Install Portability and Trace Attribution
description: "The installed `hkit` no longer depends on the checkout it was compiled in: the Python `hkit-data` CLIs are installed as a `uv tool` (with the JSON Schemas packaged in the wheel) next to `hkit`, `curate` runs the installed `hkit-medallion` when the repo has no `data-ml/`, `hkit --version` and `hkit doctor` name the build commit; agent shims pass their own agent name to `hkit run wrap`, `hkit.verify` spans carry the real verify duration, and `tool.call` spans use the canonical tool name."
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
  - data-ml/pyproject.toml
  - data-ml/src/hkit_data/medallion.py
  - data-ml/src/hkit_data/verify_common.py
updated: 2026-11-27T20:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`data_ml_dir(repo)` returns `<repo>/data-ml` when it holds `pyproject.toml`, else the `HKIT_DATA_ML_DIR` directory when it holds `pyproject.toml` (an override without one returns `None`), else `None`: no compile-time path is consulted, so a tmp repo without `data-ml/` and with `HKIT_DATA_ML_DIR` unset returns `None`. `hkit curate --digest` on such a repo runs an `hkit-medallion` executable found next to `current_exe()` or on `PATH` with the arguments `run --project-name <p> --project-filter <p> --repo-dir <repo> --hkit-storage <repo>/.storage --out-dir <repo>/.storage/medallion` and reports `medallion: refreshed` on exit 0; with no executable either, it reports `skipped (hkit-data not installed)` or, when `gold/module_health.parquet` exists, `using existing Gold (hkit-data not installed)`."
  AC-2: "`hkit --version` prints `hkit <CARGO_PKG_VERSION> (<sha>)` where `<sha>` is the compile-time `HKIT_BUILD_SHA` when non-empty, else `unknown`; `hkit --format json doctor` has an `install` object with `build_sha` (same value), `data_ml_source` (`repo`, `env`, `installed` or `null`, by the AC-1 order) and `stale` (`true`/`false` only when the repo is an agent-harness checkout, i.e. holds both `crates/hkit-cli/Cargo.toml` and `data-ml/pyproject.toml`, and `build_sha` is not `unknown`: `build_sha != git describe --always --dirty --abbrev=12`; `null` otherwise). `install` never changes doctor's `status`, `decision` or exit code."
  AC-3: "The agent shim rendered by `hkit install-user` for agent `<name>` invokes `hkit run wrap --agent <name> -- <real> <args>`, so the wrap `meta.json` `agent` is the shim's agent even when `ORCA_AGENT` names another one."
  AC-4: "`emit_verify_span` receives the verify start time: the `hkit.verify` span's `startTimeUnixNano` is that start and `endTimeUnixNano` the emit time, so a verify started 2 s before the emit yields `end - start >= 2_000_000_000`."
  AC-5: "`tool.call` spans set `code.function` to the canonical tool name (`NormalizedHookPayload.tool_name`, e.g. `shell` for a Claude `Bash` payload) and add `hkit.tool.raw_name` with the host's raw name when it is non-empty and differs."
  AC-6: "The `hkit-data` wheel built from `data-ml/` contains `hkit_data/_schemas/gold_projections.schema.json` (and every other file of `schemas/`), and `hkit_data` resolves its schemas directory to the checkout `schemas/` when that directory exists, else to the packaged `hkit_data/_schemas`; `HKIT_SCHEMA_DIR` still overrides `verify_common.schema_dir()`."
---

# SPEC-H24 — Install Portability and Trace Attribution

> **Baseline:** `main` @ `b465175`. **Horizon:** V2. **Source:** on 2026-11-27 the owner asked to confirm that `main` was installed before an alti dogfood and to report its performance, traces and quality. They then chose a `uv tool` install over a `~/.hkit` directory and asked for these bugs to be fixed before the dogfood. **Review (Gemini):** r1 `ctx_f135531241b7` FAIL, 2 P0, 4 P1, 4 P2. The P0s: `uv tool install` drops `schemas/`, which `hkit-medallion` reads, so AC-6 and T04 were added; AC citations must sit in `is_test_path` files. The P1s: `tool_spans.rs` (739 lines) needs its tests split out; existing curate/doctor tests must hide the installed `hkit-medallion`; a test `PATH` must keep `/usr/bin:/bin` because unlocked tests spawn `git`; `mise run install` needs `mkdir -p` and an absolute `hkit`. The P2s: `LazyLock` version with an empty-SHA guard, reuse of `crate::now_nanos`, `raw_tool_name` read directly and kept on `OpenSpan`, and the shim runtime test asserting the wrap argv. The report is `.storage/handoff/spec-h24-review-r1.md`, and all findings are applied. r2 `ctx_f9df0c2bb893` FAIL with 1 new narrow P0: `medallion.py` importing from `verify_common.py` is circular, so `default_schema_dir` lives in `medallion.py`. Its scratch simulation of the fixed T04 passed: ruff, 29 tests including `uv build --wheel` with all 18 schemas, and an isolated `uv tool install` whose `hkit-medallion run` exited 0 outside the checkout. Report `.storage/handoff/spec-h24-review-r2.md`, applied. No r3 (memory `spec-review-loop-cap`).

## 0. What was measured (2026-11-27, `main` @ `b465175`)

- `~/.local/bin/hkit` had been compiled in the worktree `/Users/shibuka/orca/workspaces/agent-harness/ghostshark`, which no longer existed. Its strings matched a fresh build except for the embedded `CARGO_MANIFEST_DIR`, and `data_ml_dir` (`util.rs:89`) falls back to that path when the target repo has no `data-ml/`. That is exactly the alti case, so `curate --digest` on alti would have left Gold stale. The coordinator rebuilt and reinstalled `hkit` from `main`. A plain `cp` over the signed binary was SIGKILLed (exit 137); `rm` then `cp` worked.
- `hkit --version` printed `hkit 0.1.0`, so finding the installed commit meant diffing binaries.
- 31 `wrap_*` runs: every `meta.json` and `orca.agent` said `opencode`, including 11 runs with model `claude-opus-5-5`. `adapters/agent_shim.ts:72` calls `hkit run wrap -- <real>` without `--agent`, and `run_wrap.rs:155` takes `ORCA_AGENT`, which Orca sets to `opencode` in Claude sessions too.
- All 43 `hkit.verify` spans last exactly 1 ms (`verify_span.rs:21-29` writes `end = now + 1 ms`), while `hkit verify --diff --ratchet --layer all` took 56.6 s.
- `tool.call` `code.function` mixes host spellings: `Bash` (158) next to `shell` (351), and `Write` (13) next to `write` (33). The cause is `display_tool` (`tool_spans.rs:297`), which prefers `raw_tool_name`.

## 1. Problem

1. The installed binary depends on a git checkout path at run time. Deleting a worktree or rebuilding elsewhere silently changes which Python `curate` runs, or turns the Medallion refresh off. The Python side has the same coupling: `medallion.py` and `verify_common.py` find `schemas/` at `Path(__file__).parents[3]`, which only exists in a checkout.
2. Nothing says which commit is installed, so answering "is `main` installed?" takes manual forensics.
3. Run, verify and tool spans misreport the agent, the duration and the tool, so the dogfood with/without-harness comparison would aggregate wrong numbers.

## 2. Target Behavior

### 2.1 Python tools without a compile-time path (AC-1, T01: `util.rs`, `curate.rs`)

- `util.rs` `data_ml_dir`: delete the `option_env!("CARGO_MANIFEST_DIR")` branch and update the doc comment. The order is `<repo>/data-ml`, then `HKIT_DATA_ML_DIR` (authoritative as today), then `None`.
- New `util.rs` `pub(crate) fn installed_py_tool(bin: &str) -> Option<PathBuf>`: `current_exe()`'s directory joined with `bin` when that file exists, else `crate::find_in_path(bin)` (`cli.rs:389`). This is the order the dream dispatcher already uses (`main.rs:299`). Its other callers of `data_ml_dir` (`main.rs:310`, `main.rs:385`) need no change.
- `curate.rs` `refresh_medallion`: when `data_ml_dir` returns `Some(py_dir)`, it keeps today's `uv run hkit-medallion ...` in `py_dir`. Otherwise, if `installed_py_tool("hkit-medallion")` is `Some(bin)`, run `bin` with `medallion_args(..)[2..]` (the arguments after `run hkit-medallion`) in `repo`, using `run_cmd_bounded` under the same `MEDALLION_BUDGET` and mapping the result as today. With neither, return `using existing Gold (hkit-data not installed)` when `gold/module_health.parquet` exists, else `skipped (hkit-data not installed)`.

### 2.2 Build commit in `--version` and doctor (AC-2, T01: `cli.rs`, `config.rs`, `mise.toml`)

- `cli.rs`: `pub(crate) const BUILD_SHA: &str = match option_env!("HKIT_BUILD_SHA") { Some(s) if !s.is_empty() => s, _ => "unknown" };` and `static VERSION: std::sync::LazyLock<String>` holding `format!("{} ({BUILD_SHA})", env!("CARGO_PKG_VERSION"))`, used as `#[command(version = VERSION.as_str())]`. If the `match` guard is not `const`-evaluable on the toolchain, use an equivalent `const fn`. Add no new dependency and no `build.rs`. Cargo already rebuilds when the env value changes.
- `config.rs` `run_doctor_with_mode` adds `"install": {"build_sha", "data_ml_source", "stale"}` to the report, as AC-2 defines:
  - `data_ml_source` is `repo` when `<repo>/data-ml` has `pyproject.toml`, `env` when `HKIT_DATA_ML_DIR` resolves, `installed` when `installed_py_tool("hkit-medallion")` is `Some`, else `null`.
  - `stale` runs `git -C <repo> describe --always --dirty --abbrev=12` through the existing unwrapped command helper; a failing `git` gives `null`.
  - Doctor's `status`, `decision` and exit code ignore this object.
- `mise.toml` gets a new task `install` with the description `Build hkit at HEAD and install it with hkit-data and the user adapters`:
  ```toml
  run = [
    "HKIT_BUILD_SHA=$(git describe --always --dirty --abbrev=12) cargo build --release -p hkit-cli",
    "mkdir -p ~/.local/bin && rm -f ~/.local/bin/hkit && cp target/release/hkit ~/.local/bin/hkit",
    "uv tool install --reinstall ./data-ml",
    "~/.local/bin/hkit install-user",
  ]
  ```
  `rm -f` before `cp` avoids the macOS SIGKILL of section 0. `uv tool install` puts the `[project.scripts]` (`hkit-medallion`, `hkit-dream`, `hkit-judge`, ...) in `~/.local/bin`, next to `hkit` (Gemini r1 checked this on macOS zsh).

### 2.3 Shim agent name (AC-3, T02: `adapters/agent_shim.ts`, `agent_shim.rs`)

- `agent_shim.ts`, last line of `main()`: `return run([HKIT, "run", "wrap", "--agent", "@AGENT_NAME@", "--", REAL, ...args])`. Update step 5 of the header comment to match.
- `run_wrap.rs` is unchanged: an explicit `--agent` already wins over `ORCA_AGENT`.
- Move `agent_shim.rs`'s inline `mod tests` (line 259 on) to a new `crates/hkit-cli/src/agent_shim_tests.rs`, wired with `#[cfg(test)] #[path = "agent_shim_tests.rs"] mod tests;`, without changing the tests.

### 2.4 Verify span duration (AC-4, T03: `verify_span.rs`, `verify.rs`, `ptop.rs`)

- `append_otlp_span` gets `start_unix_nano: u128, end_unix_nano: u128` and writes them as given; drop the `now_epoch_secs` import.
- `emit_verify_span` gets `started_unix_nano: u128` and passes it, with `crate::now_nanos()` (`main.rs:55`) at emit as the end. `verify.rs` `run_verify_with_mode` records `crate::now_nanos()` as its first statement and passes it.
- `ptop.rs:513` passes `crate::now_nanos()` and that value plus `1_000_000`, which keeps today's output.

### 2.5 Canonical tool names on spans (AC-5, T03: `tool_spans.rs`)

- Move `tool_spans.rs`'s inline `mod tests` (line 579 on) to a new `crates/hkit-cli/src/tool_spans_tests.rs`, wired with `#[cfg(test)] #[path = "tool_spans_tests.rs"] mod tests;`.
- Callers of `base_attributes` pass `norm.tool_name` as `code.function`. When `norm.raw_tool_name.as_deref()` is non-empty and differs from `norm.tool_name`, push `attr_str("hkit.tool.raw_name", raw)`. Delete `display_tool`.
- `OpenSpan` gets `#[serde(default)] raw_tool_name: String`, set when the pre span opens, so `on_stop` orphan spans also carry `hkit.tool.raw_name`.
- `harness/eval.py:331` (which already lowercases) and `data-ml/src/hkit_data/evidence.py:178` read `code.function` and need no change.

### 2.6 Schemas inside the `hkit-data` wheel (AC-6, T04: `data-ml/`)

- `data-ml/pyproject.toml`: `[tool.hatch.build.targets.wheel.force-include]` with `"../schemas" = "hkit_data/_schemas"`. No copy of `schemas/` is committed.
- New `hkit_data/medallion.py` `default_schema_dir(module_file: str | Path = __file__) -> Path`, defined above `DEFAULT_SCHEMAS_DIR`: returns `Path(module_file).resolve().parents[3] / "schemas"` if it is a directory, else `Path(module_file).resolve().parent / "_schemas"`. It lives in `medallion.py` because `verify_common.py:16` already imports from `medallion` (the reverse import is circular). `verify_common.py` imports it from `hkit_data.medallion`, and `schema_dir()` keeps the `HKIT_SCHEMA_DIR` override and then returns `default_schema_dir()`.
- `medallion.py`: `DEFAULT_SCHEMAS_DIR = default_schema_dir()`, and the `_REPO_ROOT / "schemas/gold_projections.schema.json"` fallback in `_write_gold_json_projections` (line 445) becomes `DEFAULT_SCHEMAS_DIR / "gold_projections.schema.json"`. `reporting.py` imports `DEFAULT_SCHEMAS_DIR` from `medallion` and is unchanged.
- `evidence.py`'s `_REPO_ROOT` default for `repo_root` is out of scope: the CLIs pass the repo explicitly.

### 2.7 Tests (AC citations only in `is_test_path` files, `crates/hkit-core/src/verify.rs:138`)

- **Test `PATH` rule.** A test that must hide or fake an installed tool sets `PATH` under `crate::tests::ENV_LOCK`, restores it afterwards, and always keeps `/usr/bin:/bin`. The no-tool form is `"/usr/bin:/bin"`; the fake-tool form is `format!("{}:/usr/bin:/bin", tmp_bin.display())`. Unlocked tests spawn `git`, which is `/usr/bin/git` on macOS.
- **T01, `curate_tests.rs`.** `// SPEC-H24:AC-1` (a) `crate::data_ml_dir` of a tmp repo without `data-ml/`, with `HKIT_DATA_ML_DIR` removed, is `None`; this is RED today because the compile-time checkout resolves. (b) A tmp repo with `harness.yaml` `project_name`, no `data-ml/`, `HKIT_DATA_ML_DIR` removed, and `PATH` holding an executable `hkit-medallion` script that writes `"$@"` to a file and exits 0: `refresh_medallion` returns `refreshed` and the recorded argv starts with `run --project-name`.
- **T01, existing curate tests.** The `curate.rs` inline test `test_refresh_medallion_reports_existing_gold_without_data_ml` expects `using existing Gold (hkit-data not installed)` with the no-tool `PATH`. `test_digest_writes_bounded_md_and_hotspots_without_external_writes` (`curate.rs:340-354`) and the `curate_tests.rs` helper `digest_hotspots_without_data_ml` (lines 10-28) also set the no-tool `PATH`, so no test runs a real `hkit-medallion` against Bronze.
- **T01, `config_tests.rs`.** `// SPEC-H24:AC-2` runs doctor under `ENV_LOCK` with the no-tool `PATH` on a tmp git repo holding `crates/hkit-cli/Cargo.toml` and `data-ml/pyproject.toml`. It asserts `install.data_ml_source == "repo"` and `install.build_sha == crate::cli::BUILD_SHA` (or the re-export). `stale` must be `null` when `BUILD_SHA == "unknown"` and a bool otherwise. A non-harness tmp repo gives `stale == null` and `data_ml_source == null`. The existing absent-`hkit-dream` test (lines 35-45) also gets the no-tool `PATH`.
- **T02, `agent_shim_tests.rs`.** `// SPEC-H24:AC-3`: the runtime test that renders the shim with a fake `hkit` printing `WRAPPER:<args>` sets `ORCA_AGENT=opencode` for the session call. For a shim rendered as `claude`, it asserts the output contains `WRAPPER:run wrap --agent claude --` and that the shim file has no `@AGENT_NAME@`.
- **T03, `verify_tests.rs`.** `// SPEC-H24:AC-4` calls `crate::verify_span::emit_verify_span` with `crate::now_nanos() - 2_000_000_000` under `ENV_LOCK` with `HKIT_OTEL_JSONL`/`TRACEPARENT` set, and asserts `end - start >= 2_000_000_000`. The existing `verify_span.rs` tests only adjust their call.
- **T03, `tool_spans_tests.rs`.** `// SPEC-H24:AC-5` sends a Claude `Bash` pre payload and asserts `code.function == "shell"` and `hkit.tool.raw_name == "Bash"`. Existing assertions on `code.function` follow the canonical name.
- **T04, `data-ml/tests/test_schema_packaging.py`.** `# SPEC-H24:AC-6` (a) runs `uv build --wheel -o <tmp>` in `data-ml/` and asserts the wheel lists `hkit_data/_schemas/gold_projections.schema.json` plus one entry per file in `schemas/`. (b) With `HKIT_SCHEMA_DIR` unset, `verify_common.schema_dir()` equals the checkout `schemas/`. (c) `medallion.default_schema_dir(<tmp>/a/b/c/hkit_data/medallion.py)` for a tmp tree without `schemas/` returns `<tmp>/a/b/c/hkit_data/_schemas`.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/util.rs`, `curate.rs`, `curate_tests.rs`, `cli.rs`, `config.rs`, `config_tests.rs`, `mise.toml` (2.1, 2.2) | AC-1, AC-2 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli`; every touched `.rs` <= 750 lines formatted |
| **T02** | `adapters/agent_shim.ts`, `crates/hkit-cli/src/agent_shim.rs`, `agent_shim_tests.rs` (new) (2.3) | AC-3 | — | `cargo fmt --all -- --check && cargo test -p hkit-cli agent_shim && bun test adapters/` |
| **T03** | `crates/hkit-cli/src/verify_span.rs`, `verify.rs`, `verify_tests.rs`, `ptop.rs`, `tool_spans.rs`, `tool_spans_tests.rs` (new) (2.4, 2.5) | AC-4, AC-5 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -p hkit-cli`; every touched `.rs` <= 750 lines formatted |
| **T04** | `data-ml/pyproject.toml`, `data-ml/src/hkit_data/verify_common.py`, `data-ml/src/hkit_data/medallion.py`, `data-ml/tests/test_schema_packaging.py` (new) (2.6) | AC-6 | — | `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q` |
| **T05** | Coordinator: `docs/tasks/SPEC-H24/*`, this spec (`status: active`, log), `docs/INDEX.md`; `mise run install`; section 5 | — | T01–T04 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

T01 to T04 touch disjoint files and run in parallel. T02 and T03 both edit Rust in `hkit-cli`, but in different files.

## 4. Non-Goals

- No `llm.call` spans or token usage for Claude sessions, because that needs transcript reading at stop. It goes in a later spec.
- No `trace_id` for antigravity hook events, the P2 of the 2026-11-24 report. It goes in a later spec.
- No change to `layers.rs` `uv run hkit-verify-etl` (ETL layer only, which alti does not use), or to `evidence.py`'s `_REPO_ROOT` default.
- No `~/.hkit` directory, install stamp file or self-update command: `uv tool` owns the Python install, and `mise run install` builds both halves from one commit.
- No rewrite of existing traces in `.storage/harness/runs`.

## 5. Verification (T05)

(1) Run `mise run install` from the merged `main`: `hkit --version` shows the `main` sha, and `which hkit-medallion` is `~/.local/bin/hkit-medallion`.
(2) `hkit --format json doctor --repo .` reports `install.stale == false` and `data_ml_source == "repo"`.
(3) In a tmp git repo with a `harness.yaml` (`project_name: probe`) and no `data-ml/`, and with `HKIT_DATA_ML_DIR` unset, `hkit curate --digest --repo <tmp>` reports `medallion: refreshed`, and its Gold `module_health_top.json` exists.
(4) `~/.local/bin/claude` contains `"--agent", "claude"`.
(5) `mise run test-all`, `mise run ci-gate` and `hkit doctor --repo .` pass.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02, T03, T04 (parallel child worktrees `h24-t01..t04`) | `opencode/hy4-flash-free` (`cent-ai/deepseek-v4.1-flash-free` first: daily free pool used up, stopped before any edit) |
| 2 | T05 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_1a6c2ce90353`, `82c6ec4` AC-1, `398cc4d` AC-2): as specified. RED was `left: Some(".../data-ml") right: None` for the AC-1 test (the compile-time checkout resolved) and `cannot find value BUILD_SHA` for AC-2. `cargo test -p hkit-cli` passed 219 + 4 + 3. Diff review found nothing to fix.
- T02 (`ctx_50872697dff8`, `26743f6` test move, `d1084ab`): RED was `WRAPPER:run wrap -- .../claude.real run something`, without `--agent`. `agent_shim` 7 passed, `bun test adapters/` 37 passed. After an Orca restart mid-run, this worker also tried to send T04's `worker_done`; Orca rejected it (`worker_identity_changed`), and both worktrees were checked clean.
- T03 (`ctx_8c64fdb38508`, `96f6c13` test move, `f0168a9`): RED for AC-5 was `left: Some("Bash") right: Some("shell")`; for AC-4 the new 6-argument call did not compile. `append_otlp_span` takes `(start, end)` as one tuple to stay under clippy's argument limit. `tool_spans.rs` went from 739 to 588 lines.
- T04 (`ctx_60e1e509da33`, `dbb92b3`): RED was `2 failed, 1 passed`. `data-ml` passed 362 tests, and the wheel carries all 18 `schemas/` files.
- T05: all four branches merged into `spec-h24` without conflicts (`58244a7`). `cargo fmt`, clippy and ruff are clean. `mise run test-all` exited 0: cargo 221 + 4 + 3 + 184, harness 58, data-ml 362, catalogs 11, adapters 37. Section 5 results:
  - (1) `mise run install` exited 0. `hkit --version` printed `hkit 0.1.0 (58244a7f4432)`, `which hkit-medallion` gave `~/.local/bin/hkit-medallion`, and `uv tool` installed 8 executables.
  - (2) Doctor on this repo gave `install` = `{"build_sha": "58244a7f4432", "data_ml_source": "repo", "stale": false}` with status `ok`. On a tmp repo it gave `data_ml_source: "installed"` and `stale: null`.
  - (3) On a tmp git repo with `project_name: probe`, no `data-ml/` and `HKIT_DATA_ML_DIR` unset, `hkit curate --digest` reported `medallion: refreshed` in 4.2 s. Its Gold `module_health_top.json` lists `a.py` (1 fix).
  - (4) `~/.local/bin/claude:72` and `~/.opencode/bin/opencode:72` pass `"--agent", "claude"` and `"--agent", "opencode"`.
  - (5) A live `hkit.verify` span written with `HKIT_OTEL_JSONL`/`TRACEPARENT` set lasted 112139 ms; it was 1 ms before. `hkit verify --layer contract` passed, as did `mise run ci-gate` and `hkit doctor --repo .`.
