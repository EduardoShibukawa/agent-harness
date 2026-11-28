---
type: Spec
id: SPEC-H31
title: Generated Symbol Map as an opencode Root Instruction
description: "Generate a small symbol map of a repo's large files with hkit at worktree setup and inject it as an opencode root instruction. Round 6 measured −46,5% full-read chars and ≈ −22.600 net tok/run on alti with an oracle map of ~3,7k chars. This spec makes hkit produce that map generically (no task knowledge), writes it to .storage/h30_map.md, and merges an `instructions` entry into .opencode/opencode.json. agent-harness workers are the measurement surface (READ-only on product code); no new alti A/B."
rag_index: false
tags: [spec, tokens, symbol-map, opencode, setup, dogfood]
related:
  - crates/hkit-cli/src/intel.rs
  - crates/hkit-core/src/verify.rs
  - crates/hkit-cli/src/config.rs
  - crates/hkit-core/src/config.rs
  - adapters/opencode_plugin.ts
  - mise.toml
  - .storage/dogfood-h24/round6/REPORT.md
created: 2026-11-28T00:00:00Z
updated: 2026-11-28T00:00:00Z
horizon: V2
adrs: []
status: draft
acs:
  AC-1: "`crates/hkit-core/src/verify.rs` gains a pure `build_symbol_map(files: &[(String, String)]) -> String` (next to `extract_public_symbols` at :406), where each item is `(repo-relative path, source)`. For each file it emits one line `- `<path>` (<line count>): ` + `name:line` symbols from `extract_public_symbols`, in input order, with test symbols capped at 10 and others at 40 (the cap logic of .storage/dogfood-h24/tools/make_map6.py:17). It prepends the two header lines of make_map6.py:23-25. It is deterministic for identical input and never emits a symbol whose name starts with `_`. It does not read the filesystem or shell out."
  AC-2: "`crates/hkit-cli/src/intel.rs` gains `run_symbol_map(repo: &Path, out: &Path) -> i32` (next to `run_intel` at :112). It selects files by byte size on disk (largest first, excluding .storage/, .git/, lockfiles, and generated/vendor dirs), capped at `max_files` (default 12) and `max_chars` (default 4000), reads each source with `fs::read_to_string(...).ok()` (skip unreadable/non-UTF8), calls `build_symbol_map`, writes `out` atomically via a temp file + `fs::rename`, and prints `<out> <chars> chars <n> files`. A repo with no eligible files still writes the two header lines and reports 0 files. Exit 0 on success, 1 on write failure (error on stderr)."
  AC-3: "A new CLI command `hkit symbol-map` (`cli.rs` variant + `main.rs` dispatch) exposes `--repo <path>` (default `.`), `--out <path>` (default `<repo>/.storage/h30_map.md`), `--max-files <n>` and `--max-chars <n>`. The generated map is git-ignored by the existing `.storage/` rule; no new ignore entry is needed. `hkit symbol-map --repo <wt>` is safe to run repeatedly and is idempotent for an unchanged repo."
  AC-4: "A new typed field `context_map: Option<ContextMapConfig>` on `HarnessConfig` (`crates/hkit-core/src/config.rs:226`, beside `context_budget`), with `ContextMapConfig { enabled: bool, max_files: u32, max_chars: u32, instruction_path: String }` all `#[serde(default)]`. `self_improvement: Value` stays opaque and untouched. `schemas/harness_config.schema.json` gains the matching optional property; `deny_unknown_fields` stays in force. When `context_map.enabled` is false or absent, no file is written and no config is merged."
  AC-5: "`crates/hkit-cli/src/config.rs` gains `run_symbol_map_setup(repo: &Path, cfg: &HarnessConfig) -> i32`, called from `mise run install` (the `install` task at `mise.toml:64`) for each worktree, NOT from `hkit init` or `hkit attach`. It calls the AC-2 generator with the config values and merges `instruction_path` into an existing `.opencode/opencode.json` `instructions` array (dedup by exact string, preserve other entries, create the file if missing). It never modifies global `~/.config/opencode`, never touches Bronze, and is a no-op when `enabled` is false. `hkit doctor` reports the map path and char count when enabled."
---

# SPEC-H31 — Generated Symbol Map as an opencode Root Instruction

> **Baseline:** agent-harness `spec-h30` @ `474181f` (branch pushed; **no PR #27 exists** — see §6). **Horizon:** V2. **Owner decision (2026-11-28):** promote the round-6 alternative 3 (symbol map) to a spec; measure on agent-harness workers (READ-only on product code), no new alti A/B. Free models only (`opencode/hy4-flash-free`). Coordinator writes specs/briefs/docs only; implementation goes to Orca workers. **Review:** Gemini r1 pending.

## 0. Evidence
1. **Round 6** (`.storage/dogfood-h24/round6/REPORT.md`): n = 3 alti runs, same blind prompt (sha1 `637b703`), only change vs round 5 hk was an "oracle" map of ~3.712 chars injected via `.opencode/opencode.json` `instructions`. Median full-read chars/run 151.840 → 81.177 (**−46,5%**); `app.py` and `test_ui_js.py` full reads → 0. At 2,96 chars/tok that is **−23.873 tok/run** avoided against ~1.254 tok/run fixed map cost, net ≈ **−22.600 tok/run**, well above the ~13k ceiling the handoff estimated.
2. **The map was task-knowledge oracle** (`.storage/dogfood-h24/tools/make_map6.py:18-21` hardcoded 12 alti paths). This spec's AC-1/AC-2 remove that: files are selected by size generically, so the mechanism works in any repo. The oracle is the **ceiling**, not the expected effect; the expected effect is measured in §5.
3. **Format already exists.** `hkit intel --file` prints `path:line [kind] signature` (`crates/hkit-cli/src/intel.rs:146-150`) from the pure extractor `extract_public_symbols` (`crates/hkit-core/src/verify.rs:406-428`), kinds `fn|struct|enum|trait|const|class|interface|type` (`:430-495`). AC-1 reuses it; no new parser.
4. **No generation, injection, or config field exists today.** `hkit init` writes only `harness.yaml` (`crates/hkit-cli/src/config.rs:336-378`); `hkit attach` writes plugin/extension templates but never `.opencode/opencode.json` (`:82-104`); `adapters/opencode_plugin.ts` is hooks-only. `HarnessConfig` (`crates/hkit-core/src/config.rs:193-227`) has `context_budget` but no map field. AC-4/AC-5 add exactly these two missing pieces. Round 6 used a shell-written `opencode.json` (`setup_aging6.sh:11`) — hkit must own that write.
5. **Instruction injection works.** opencode discovers root instructions from `.opencode/opencode.json` `instructions` (the round-6 mechanism, verified by 3 settled workers). One entry appeared per worktree; no duplication was observed in H30 (`.storage/dogfood-h24/cache-probe/FINDINGS.md`). The map is additive to `AGENTS.md`, not a replacement.

## 1. Questions for the reviewer
- **Q1.** Is selecting files by byte size (AC-2) a good proxy for "files a worker will fully read"? Round 6 used task-knowledge; an alternative ranking is by line count or by git-log churn. List the failure mode you consider most likely.
- **Q2.** Is merging `instructions` into `.opencode/opencode.json` at `mise run install` too late? Worktrees in the H30 flow run `mise trust && mise run sync && mise run web-install` for alti, but agent-harness workers install hkit globally. Where exactly should the write happen so an Orca worker sees it at session start?
- **Q3.** Does a second root instruction (map + AGENTS.md) risk the "Instructions from:" duplication that H30 proved absent for CLAUDE.md/AGENTS.md? Check the opencode 2.3.2 binary strings if available.

## 2. Target Behavior
### 2.1 Pure map builder (AC-1; T01)
- Add `build_symbol_map` to `crates/hkit-core/src/verify.rs` (currently 687 lines; stay ≤ 750 formatted). Export it from `crates/hkit-core/src/lib.rs` next to `extract_public_symbols` (the `pub use verify::*` glob at `lib.rs` may already cover it — confirm; do not duplicate).
- Input is `&[(String, String)]` so the function stays Sans-IO and testable. Line count = `source.lines().count()`. Symbols = `extract_public_symbols(path, source)`, filtered to names not starting with `_`, emitted as `name:line`, capped 10 for `tests/` paths or paths containing `.test.`, else 40.
- Header lines are exactly those of `make_map6.py:23-25` (title + "read only the range you need" + format line). A file with no symbols still gets its `- `path` (n): ` line.
- **Citation/RED:** `is_test_path` accepts only `*_tests.rs`. Put `// SPEC-H31:AC-1` and `// SPEC-H31:AC-2` in `crates/hkit-cli/src/intel_tests.rs` (create it if absent; mirror the `verify_tests.rs` pattern from H30). The RED commit must compile and fail on an assertion, driving only pre-existing symbols; a core unit test in `verify.rs`'s `#[cfg(test)]` block is extra, not a substitute.

### 2.2 Generator CLI (AC-2, AC-3; T02)
- `IntelArgs` (`cli.rs:79-96`) gains `symbol_map: bool`, `out: Option<PathBuf>`, `max_files: Option<usize>`, `max_chars: Option<usize>`. `main.rs:99-117` passes them through; `intel.rs` dispatches to `run_symbol_map` when `symbol_map` is set (before the other modes).
- Alternatively expose a dedicated `Commands::SymbolMap` variant — the implementer chooses the smaller diff, but the CLI surface must be exactly `hkit symbol-map --repo --out --max-files --max-chars`. Document the choice in the commit message.
- Selection: `fs::read_dir` recursive over the repo, skip `.git`, `.storage`, `node_modules`, `vendor`, `target`, `dist`, and any path containing `/generated/`; skip files > `max_chars` *bytes* only after reading (avoid huge reads by filtering on `metadata.len()` first). Sort descending by length, take `max_files`, stop when accumulated map chars would exceed `max_chars` (truncate the last file's symbol list, never a partial line).
- Atomic write to `out`: write to `<out>.tmp-<pid>`, then `fs::rename`. Print `<out> <chars> chars <n> files` on stdout. No `.unwrap()`, `.expect()`, `panic!()` (`#![deny(...)]` applies to tests too).

### 2.3 Config + setup hook (AC-4, AC-5; T03)
- `ContextMapConfig` struct in `crates/hkit-core/src/config.rs`, field on `HarnessConfig` at `:226` next to `context_budget`. Add the property to `schemas/harness_config.schema.json` with `additionalProperties: false` on the nested object. `parse_harness_config` (`:229`) must still fail closed on unknown fields.
- The `install` task (`mise.toml:64`) calls a new `hkit` entry point, e.g. `hkit symbol-map --setup --repo .`, which reads `harness.yaml`, runs the generator with config values, and merges `.opencode/opencode.json`. Keep `init`/`attach` behaviour unchanged.
- JSON merge: parse `.opencode/opencode.json` if present (invalid JSON → print a warning and return 1, do not overwrite), ensure `instructions: []` is an array of strings, append `instruction_path` only if absent, pretty-print with 2-space indent. Other keys are preserved byte-for-byte in value, not necessarily in whitespace order — state this in the brief.
- `hkit doctor` adds one line: `symbol map: <path> (<n> chars, enabled/disabled)`.
- Default `harness.yaml` in this repo: set `context_map.enabled: false` in the T03 change so nothing is written until the owner opts in for measurements. The §5 measurements use a worktree-local edit of that flag, committed on the measurement branch only if the owner approves.

### 2.4 agent-harness measurement (T04, later, owner-gated)
- Use fresh agent-harness worktrees (`--setup skip`), apply `context_map.enabled: true`, run `mise run install`, then dispatch blind-prompt workers with `orca orchestration worker-start ... --agent opencode --model opencode/hy4-flash-free`.
- READ-only on product code: workers may edit only `.storage/dogfood-h24/h31/` logs and their own scratch files; no `crates/`, `adapters/`, `schemas/` or `mise.toml` edits.
- Measure full-read chars/run with `.storage/dogfood-h24/tools/collect.py` + `tool_sizes.py` (ROUNDS=6,7, SUFFIX=_r7), compare to round 6 hk and to the round-5 hk baseline. n = 3 per arm. No alti worktree, no product diff.

## 3. Leaf Tasks
| ID | Repo | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|---|
| **T01** | agent-harness | `crates/hkit-core/src/verify.rs`, `crates/hkit-core/src/lib.rs`, `crates/hkit-cli/src/intel_tests.rs` (new) | AC-1 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q` |
| **T02** | agent-harness | `crates/hkit-cli/src/cli.rs`, `crates/hkit-cli/src/main.rs`, `crates/hkit-cli/src/intel.rs` | AC-2, AC-3 | T01 | same as T01 |
| **T03** | agent-harness | `crates/hkit-core/src/config.rs`, `schemas/harness_config.schema.json`, `crates/hkit-cli/src/config.rs`, `mise.toml`, `harness.yaml` (enabled: false) | AC-4, AC-5 | T02 | `mise run test-all`, `mise run ci-gate`, `hkit doctor --repo .`; contract PASS |
| **T04** | agent-harness | worktrees + `.storage/dogfood-h24/h31/` only | — | T03 + owner gate | workers settled, no product diff, `collect.py`/`tool_sizes.py` report |

- Wave 1: T01 then T02 (T02 depends on the exported builder). T03 after T02 merged. T04 only after explicit owner approval.
- Model `opencode/hy4-flash-free` everywhere (Cent AI no longer lists `deepseek-v4.1-flash-free`; `model_not_found` on 2026-11-27).
- Briefs inline each task's ACs and `file:line` anchors into `.storage/handoff/h31-briefs/`; tasks sized ≤ ~70 calls. Each brief starts with `hkit run worker-env --spec SPEC-H31 --agent opencode --worktree <wt> --model <model>`.
- No `opencode` without `--standalone`; no non-standalone `opencode` while workers are live. Check `pgrep -fl 'opencode.real serve --service'` before each wave, on `worker_done`, and after (PID 27852 is the chat runtime, benign; beware the command line's own false positive).
- Multiline prompt/spec text via files (`--spec-file`, `--body-file`), never heredoc.

## 4. Non-Goals
- No alti worktree, no alti A/B, no push/PR to alti. No push/PR anywhere without owner approval.
- No change to the blind prompt (sha1 `637b703`), no change to `harness/ab_test.py` prompts or eval goldens.
- No rename of `AGENTS.md`, `CLAUDE.md`, `slop_budget`, `HG-RATCHET-*`, or any H30 artifact. H30 is token-neutral; H31 is the token lever.
- No tree-sitter in core: the map builder is pure string scanning over `extract_public_symbols`; tree-sitter stays CLI-only (`crates/hkit-cli/src/ast.rs`).
- No global files: `~/.claude`, `~/.config/opencode`, `~/.pi` and Bronze stay untouched. Use `git -C <path>` for any Bronze inspection.
- No daemon/self-improvement loop: setup is `--once` per worktree.

## 5. Verification
1. **Merge T01–T03**, run `mise run install`, then `mise run test-all`, `mise run ci-gate`, `hkit verify --layer contract`, `hkit doctor --repo .`.
2. **Determinism check** in a scratch repo: run `hkit symbol-map --repo <repo> --out <repo>/.storage/h30_map.md`; confirm the output equals `build_symbol_map` over the same files, char count ≤ `max_chars`, and a second run is byte-identical. Confirm `.storage/` ignores it (`git status --short` clean).
3. **Injection check** with `opencode --standalone run` through the capture proxy (`.storage/dogfood-h24/cache-probe/`): with `context_map.enabled: true`, one request shows exactly two instruction entries — the map and `AGENTS.md`; with `enabled: false`, only `AGENTS.md`. This answers reviewer Q3 empirically.
4. **Measurement (T04, owner-gated):** n = 3 per arm, same blind prompt, full-read chars/run as the primary criterion; compare to round-6 oracle map (ceiling) and round-5 plain hk (baseline). Report medians, misses, and gates. No product diff in worker branches.
5. **Closeout (coordinator).** Set `status: active` and update `docs/INDEX.md` only after the owner approves the PR — noting H30's PR #27 does not exist, so resolve that first (see §6).
6. **Process.** `pgrep -fl 'opencode.real serve --service'` before each wave, on `worker_done`, and after; no non-standalone `opencode` while workers are live.

## 6. Execution Log
- 2026-11-28: spec drafted on branch `spec-h30` @ `474181f` (no new branch yet — coordinator to create `spec-h31` before review). Inputs: round-6 report, `make_map6.py`, `setup_aging6.sh`, explorer anchors (subagent `ses_dde7f0fa1ffe5wkvoeA8yLv125`). `file:line` anchors verified against the working tree before drafting. Gemini review r1 pending (brief to be written to `.storage/handoff/spec-h31-review-brief.md`). No commit yet.
- 2026-11-28: **H30 closeout discrepancy** — contrary to `HANDOFF.md`, `gh pr view 27` and `gh api repos/EduardoShibukawa/agent-harness/pulls/27` return 404; `gh pr list --state all` ends at #26 (SPEC-H29, MERGED). Branch `origin/spec-h30` @ `474181f` is pushed and in sync with local; no PR was opened. Owner must decide: open the PR, or set H30 `status: active` directly. Do not set H30 active without that decision.
