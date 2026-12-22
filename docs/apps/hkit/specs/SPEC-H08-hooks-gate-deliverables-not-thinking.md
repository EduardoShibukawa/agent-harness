---
type: Spec
id: SPEC-H08
title: Hooks Gate Deliverables, Not Thinking
description: Hooks must not block reading, building, research outside the repo, memory writes or their own recovery; they gate commits, worker_done and final stops. Each relaxation is a closed allowlist in the Sans-IO core. Also closes the SPEC-H07 dogfood and post-merge review gaps (ATR ranges and test names, ratchet scope, test-file exclusion, fail-open contract edges).
rag_index: false
tags: [spec, hooks, stop-gate, commit-gate, bronze, headless, config, contract, atr, ratchet, dogfood]
related:
  - docs/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md
  - docs/specs/SPEC-H07-product-repo-portability-for-contracts.md
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-core/src/hooks.rs
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-cli/src/hook_state.rs
updated: 2026-11-26T16:00:00Z
horizon: V1
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
surfaces: [cli]
acs:
  AC-1: "With an invalid or newer harness.yaml, the Bronze, secret-argv and sleep-poll checks still run; read-only tools and single-segment commands on the recovery allowlist (section 3.1), whose first token is the bare name git, cargo or hkit (no slash), are allowed; anything else is denied with HG-CONFIG-INVALID."
  AC-2: "HG-HEADLESS-NO-QUESTION fires only when the worker marker chosen by T00 is present; a session without it may ask questions."
  AC-3: "Write and Edit to .claude/projects/<project>/memory/<file> are allowed when the path has no '..' component, does not end in .jsonl, and <project> is a single segment other than memory or subagents; shell commands and every other path under .claude/projects stay denied."
  AC-4: "When every dirty path is on the docs allowlist (section 3.4), the stop, worker_done and git commit gates (they share run_hook_stop) pass without a code receipt: they require a valid harness.yaml and CLAUDE.md within its line budget, plus the in-process contract layer when docs/tasks/ exists; any other dirty path keeps the full receipt requirement."
  AC-5: "The commit pre-hook accepts exactly `hkit verify [--diff] [--ratchet] [--layer all] && git commit <commit args>` with no other operator, no env prefix, no --help/--version/--repo and no git -C, where both first tokens are the bare names hkit and git (no slash); every other form keeps today's gate."
  AC-6: "A ranged citation ATR-<L><D> followed by ' through ', '..' or '-' and an end ID (optionally without the ATR- prefix or the letters) expands to every ID in between when the letters match, the digit width matches, start <= end and the span is at most 50; otherwise only the two literal IDs count."
  AC-7: "A test function named test_atr_<letters><digits> followed by '_' or the end of the name (any case, letters non-empty) cites ATR-<LETTERS><DIGITS>."
  AC-8: "The slop baseline records scope_hash (scan roots + pack extensions); a non-empty stored hash that differs from the current one re-ratifies the baseline instead of failing, the hard SlopBudget caps still apply, and SLOP_METRICS_VERSION goes to 4 so old baselines migrate once."
  AC-9: "Test files are excluded the same way for built-in and configured slop roots, and the contract's test detection uses the same list: tests/ or __tests__/ components, test_*.py, *_test.py, *_tests.rs, *.test.{ts,tsx,js,jsx}, *.spec.{ts,tsx,js,jsx}."
  AC-10: "An empty or whitespace-only contract.vision or slop_budget.scan_roots entry is HG-CONFIG-INVALID; the spec schema requires acs or atrs (anyOf) and atrs has minItems 1."
  AC-11: "Fail-closed contract edges: a non-string status, an ATR whose frontmatter id differs from its file-name id, and an ATR document with zero gates are HG-DOC-CONTRACT-MISSING; a gate row written as |**ATR-K01**| (no spaces) still parses."
---

# SPEC-H08 — Hooks Gate Deliverables, Not Thinking

> **Baseline:** `main` @ `3922e44` (SPEC-H07 merged); `docs/INDEX.md` repair in PR #4. **Revision 3** after two Gemini reviews (rev 1 FAIL 7 P0 / 7 P1 / 4 P2; rev 2 FAIL 1 P0 / 3 P1 / 4 P2, every rev-1 item FIXED or CUT-OK; rev-2 items applied here), and folding in the post-merge SPEC-H07 review (FAIL, 1 P0 / 4 P1 / 3 P2). Both reports: `/tmp/spec-h08-review.md`, `/tmp/spec-h07-review.md`.

## 1. Principle

A hook may stop an agent from **shipping** something unverified: a commit, a `worker_done`, or a final stop with a dirty tree. It must not stop an agent from **thinking**: reading, searching, building, running tests, writing notes or research outside the repo, saving memory, or recovering from a broken config. Every relaxation below is a closed allowlist implemented as a pure function in `hkit-core/src/shell_policy.rs`; anything not on a list keeps today's fail-closed behavior.

## 2. Problems (evidence)

| # | Block | Where | Cause |
|---|---|---|---|
| P1 | A new `harness.yaml` key locked every command, even `git diff` and `cargo build`, until the binary was rebuilt. | `hkit-cli/src/hook.rs:592-602` | `evaluate_pre` returns HG-CONFIG-INVALID before any other check. |
| P2 | The coordinator could not ask the human a question. | `hkit-cli/src/loop_guard_state.rs:286-291` | "Headless" means `ORCA_AGENT_SESSION_ID` is set, and every Orca agent session sets it. |
| P3 | Saving agent memory was blocked. | `hkit-core/src/lib.rs:48`, `harness.yaml:11`, matched by `hkit-core/src/shell_policy.rs:25-67` | `.claude/projects` is protected as a whole, including `*/memory/`. |
| P4 | Editing a spec needed a full `hkit verify --diff` before the turn could end. | `hkit-core/src/hooks.rs:127-182`, `hkit-cli/src/hook_state.rs:345-411` | A docs-only dirty tree needs the same receipt as a code change. |
| P5 | `hkit verify --diff && git commit ...` was denied. | `hkit-cli/src/hook_state.rs:531-567` | The pre-hook judges the command before the verify inside it runs. |
| D1 | alti cites gates as ranges (`ATR-A01 through ATR-A07`, `ATR-T01..T04`). | `hkit-core/src/contract.rs:144-176` | Only literal tokens count. |
| D2 | alti names tests `test_atr_a02_*`. | same | Not recognized. |
| D3 | Widening `scan_roots` failed the ratchet (suppressions 31 -> 38). | `hkit-cli/src/verify.rs:145-154` | A scope change reads as a regression. |
| R1 | `*.test.ts` / `*.spec.ts` inside configured roots count as product code; `is_test` misses `.test.tsx`, `.spec.*`. | `hkit-cli/src/verify.rs:196-205`, `hkit-cli/src/contract.rs:159-166` | Python-only patterns. |
| R2 | `scan_roots: [""]` scans zero files and silently disables the ratchet; empty `vision` passes. | `hkit-core/src/config.rs:243-339` | The schema has `minLength: 1`, Rust does not validate. |
| R3 | Non-string `status` is read as `active`; an ATR whose frontmatter `id` differs from its file name drops its gates; a zero-gate ATR passes. | `hkit-core/src/contract.rs:130-141,389` | Fail-open edges. |

Cut from revision 1: the root `ruff format` drift (P6). `hkit verify` runs Python inside `data-ml/` (`hkit-cli/src/layers.rs:68`), which is already formatted, so it never blocked a worker. "`--update-ratchet` writes on Deny" is also cut: it was a two-step ratchet bypass.

## 3. Target Behavior

### 3.1 Recovery allowlist (P1)
On a config error, `evaluate_pre` first runs `evaluate_pre_tool_use` (Bronze, secret argv, sleep poll) with the built-in protected paths, then `shell_policy::recovery_allowed(input)`. That function allows only:
- read-only tools with no command;
- a single shell segment: no `|`, `;`, `&`, `&&`, `||`, `>`, `<`, `$(`, backticks, newline, parentheses, braces or `VAR=`/`env` prefix, whose first token is the bare literal `git`, `cargo` or `hkit` (never a path such as `/tmp/fake/hkit`: `find_command_head` strips directories and must not be used here), and whose argv is one of:
  - `git status|diff|log|show|rev-parse|ls-files` with none of `-c`, `--config-env`, `--output`, `--ext-diff`, `--exec-path`, `--git-dir`, `--work-tree`, `-C`; `git branch --show-current`;
  - `cargo check|build|test`; `cargo fmt` only with `--check` (also after `--`, as in `cargo fmt --all -- --check`); `cargo clippy` without `--fix` or `--allow-dirty`;
  - `hkit doctor`.

Everything else stays HG-CONFIG-INVALID. The hint names `hkit doctor --repo .` and rebuilding hkit. Accepted risk: `cargo build`/`test` run the repo's own build scripts and tests, which the agent cannot change while mutating tools are denied.

### 3.2 Questions (P2)
T00 compares the environment of an interactive Orca chat with a dispatched worker (env var names only). **T00 result (2026-11-26):** `ORCA_AGENT_SESSION_ID`, `ORCA_STRUCTURED_SESSION=1` and `ORCA_CHAT_SCRATCH_DIR` are set in the interactive chat and in both workers probed (opencode `hy4-flash-free`, antigravity `gemini-4-hydrogen`); `CLAUDE_CODE_SESSION_ATTENDED` is `0` even in the attended chat. Only workers carry `ORCA_TERMINAL_HANDLE`, but a human running an agent in an Orca terminal would too, so presence alone is not enough. Every dispatched worker handle Orca returned starts with `structworker_`. **Decision:** HG-HEADLESS-NO-QUESTION fires only when `ORCA_TERMINAL_HANDLE` starts with `structworker_`. A Claude worker was not probed at the time (paid model); on 2026-11-26 (SPEC-H11 T04) a dispatched Claude worker (`ctx_9746a65a8ce7`) had a `structworker_` handle and its AskUserQuestion was denied with HG-HEADLESS-NO-QUESTION. If one variable is present in every worker and absent in chats, HG-HEADLESS-NO-QUESTION keys on it. If none exists, the block keys on an explicit `HKIT_HEADLESS=1` that `hkit run worker-env` exports, and T00 records that Orca workers started without it may ask questions.

### 3.3 Memory (P3)
`shell_policy::is_agent_memory_path(path)` is true only for `<anything>/.claude/projects/<project>/memory` and paths below it, where the path has no `..` component, does not end in `.jsonl`, and `<project>` is one segment other than `memory` or `subagents`. `<project>` must also be non-empty and not `.`, and the first `.claude/projects` pair in the path is the one checked. `evaluate_pre_tool_use` skips HG-BRONZE-READONLY only for mutating file tools with no shell command (`is_mutating_tool` and `command.is_none()`, which covers Claude `Write`/`Edit`, AGY `write_to_file`/`replace_file_content` and OpenCode `edit`) whose target satisfies it. Shell commands, `ln`, and inline interpreters touching `.claude/projects` keep today's deny. `lib.rs:48` and `harness.yaml:11` stay unchanged.

### 3.4 Docs-only stop (P4)
`hook_state.rs` decides docs-only from `git status --porcelain` (renames: both paths; untracked dirs expanded). The allowlist is `docs/**/*.md`, `templates/**/*.md`, and the root files `README.md`, `ARCHITECTURE.md`, `CONVENTIONS.md`, `VISION_AND_MVP.md` and `CLAUDE.md`. Everything else, including `skills/`, `specs/` and anything under a stack root, is code. When docs-only, the stop, `worker_done` and `git commit` gates (all three go through `run_hook_stop`) pass without a code receipt when `harness.yaml` is valid, `CLAUDE.md` stays within `slop_budget.claude_md_max_lines`, and, only if `docs/tasks/` exists (the SPEC-H06 adoption rule), the in-process `crate::contract::check_contract` passes. A repo without `docs/tasks/` and without `VISION_AND_MVP.md` can still edit its README. `hooks.rs::evaluate_stop_gate` is unchanged.

### 3.5 Verify-then-commit (P5)
`shell_policy::is_verify_then_commit(cmd)` is true only for exactly two segments joined by one `&&`, no other operator or env prefix. Both first tokens are the bare literals `hkit` and `git` (no `/`). Segment one is `hkit verify` with flags limited to `--diff`, `--ratchet` and `--layer all`. Segment two is a `git commit` that today's `red_commit_gate` grammar accepts for flags (`-m`/`--message`/`-F`/`--file`/`-q`), with no `-C`, `--git-dir` or `--no-verify`. `pre_receipt_gate` returns None for it.

### 3.6 Citations (D1, D2, R3)
ATR parsing moves from `contract.rs` to a new core module `atr.rs` (gate rows, doc id, citations), keeping `contract.rs` under budget. Grammar:
- **Range:** `ATR-<L><D>` then ` through `, `..` or `-`, then `[ATR-][<L>]<D>`. Same letters, same digit width, start <= end, span <= 50: expand. Otherwise count only the literal IDs.
- **Test name:** `test_atr_<letters><digits>` followed by `_` or the end of the identifier, case-insensitive, letters non-empty.
- **Rows:** accept `|**ATR-K01**|` and `| **ATR-K01** |`.
- **Fail-closed edges:** a doc id that differs from the file-name prefix, a zero-gate ATR, or a non-string `status` is HG-DOC-CONTRACT-MISSING.

### 3.7 Ratchet scope and test files (D3, R1, R2)
- `SlopMetrics.scope_hash` is blake3 of the sorted scan roots plus the pack extensions. When the stored hash is non-empty and differs, re-ratify. The hard `SlopBudget` caps still deny. `SLOP_METRICS_VERSION` 3 -> 4 handles old baselines once.
- One test-file predicate, shared by `is_slop_scan_path` (built-in and configured roots) and the contract's `is_test`, covering the AC-9 list.
- `validate_harness_config` rejects empty or whitespace `contract.vision` and `scan_roots` entries. The spec schema gets `anyOf` acs/atrs and `atrs.minItems: 1`, and the duplicate `additionalProperties` key is dropped.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T00** | Probe, coordinator: env var names of this chat vs. a dispatched opencode worker and a Claude worker; record the decision in §3.2 | — | — | decision recorded |
| **T01** | `crates/hkit-core/src/shell_policy.rs` (`recovery_allowed`, `is_agent_memory_path`, `is_verify_then_commit`), `crates/hkit-core/src/shell_policy_tests.rs` (new, `#[path]`), `crates/hkit-core/src/hooks.rs` (memory carve-out in `evaluate_pre_tool_use`) | AC-1, AC-3, AC-5 | — | `cargo test -p hkit-core shell_policy` |
| **T02** | `crates/hkit-cli/src/hook.rs` (config-error path), `crates/hkit-cli/src/hook_tests.rs` | AC-1, AC-3 | T01 | `cargo test -p hkit-cli hook` |
| **T03** | `crates/hkit-cli/src/hook_state.rs` (docs-only, verify-then-commit), `crates/hkit-cli/src/hook_state_tests.rs` | AC-4, AC-5 | T01 | `cargo test -p hkit-cli hook_state` |
| **T04** | `crates/hkit-cli/src/loop_guard_state.rs`, `crates/hkit-cli/src/loop_guard_state_tests.rs`, and only if T00 picks the fallback: `crates/hkit-cli/src/run.rs` (`worker-env` exports `HKIT_HEADLESS=1`), `crates/hkit-cli/src/run_tests.rs` | AC-2 | T00 | `cargo test -p hkit-cli loop_guard` |
| **T05** | `crates/hkit-core/src/atr.rs` (new), `crates/hkit-core/src/atr_tests.rs` (new; SPEC-H07 ATR tests move here from `contract_tests.rs`), `crates/hkit-core/src/contract.rs`, `crates/hkit-core/src/contract_tests.rs`, `crates/hkit-core/src/lib.rs` (`pub mod atr`) | AC-6, AC-7, AC-11 | — | `cargo test -p hkit-core` |
| **T06** | `crates/hkit-core/src/lib.rs` (`scope_hash`, version 4), `crates/hkit-core/src/verify.rs` (ratchet), `crates/hkit-core/src/config.rs` (empty-value validation), `crates/hkit-cli/src/verify.rs` (shared test predicate, scope hash), `crates/hkit-cli/src/verify_tests.rs` | AC-8, AC-9, AC-10 (the config-validation test lives in `verify_tests.rs`, not in `config.rs`'s inline module) | T05 | `cargo test --workspace` |
| **T07** | `schemas/spec_contract.schema.json`, `data-ml/tests/test_contracts.py`, `crates/hkit-cli/src/contract.rs` (`is_test` uses the shared predicate), `crates/hkit-cli/src/contract_tests.rs` | AC-9, AC-10 | T06 | `cd data-ml && uv run pytest -q tests/test_contracts.py` + `cargo test -p hkit-cli contract` |
| **T08** | Coordinator: `docs/tasks/SPEC-H08/*`, this spec (`status: active`, execution log), `docs/INDEX.md`, `CLAUDE.md` (module map: `atr`); rebuild and reinstall `hkit`; rerun the alti dogfood contract to measure ranges and test names | — | all | `hkit verify --layer contract`, `mise run test-all` |

Serial chains: `shell_policy.rs` is T01 only; core `lib.rs` T05 -> T06; CLI `verify.rs`/`contract.rs` T06 -> T07. Parallel waves: {T00, T01, T05}, then {T02, T03, T04, T06}, then {T07}, then {T08}. Every AC is cited by a test in a `*_tests.rs` or `data-ml/tests/` file, never in an inline `#[cfg(test)]` module, which the contract does not read.

## 5. Non-Goals

- No relaxation of the commit, `worker_done` or final-stop gates for code changes.
- No change to Bronze protection of transcripts or other `.claude/projects` content.
- No `--update-ratchet` behavior change; an owner still removes the baseline file by hand.
- No root `ruff format` cleanup (separate chore if wanted).
- No alti-side work (UI snapshot producer, DESIGN.md fields, ATR-A04/A05 sub-case tests).

## 6. Design

No new CLI flags. Hints stay one line and name the next command.

```yaml probes
- argv: ["hkit", "verify", "--help"]
  expect: help
- argv: ["hkit", "doctor", "--repo", "/nonexistent"]
  expect: fail
```

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 0 | T00 env probe (coordinator + one opencode worker) | `opencode/hy4-flash-free` |
| 1 | T01, T05 | `opencode/hy4-flash-free` |
| 2 | T04, T06 (+ T01 review fix) | `opencode/hy4-flash-free` |
| 3 | T02, T03, T07 | `opencode/hy4-flash-free` |
| 4 | T08 (coordinator) | — |

Spec reviews before execution: Gemini `gemini-4-hydrogen` rev 1 FAIL (7 P0), rev 2 FAIL (1 P0, path-prefixed binaries), rev 3 applied.

Issues found during execution:

- T01 review: `cargo build --config build.rustc-wrapper=...` runs an arbitrary program and `--manifest-path` leaves the repo, so both, plus `-Z`, are rejected. The first draft also denied `hkit doctor --repo .`, the command the HG-CONFIG-INVALID hint recommends.
- T02: a pre-existing test in `config_tests.rs` asserted that `git status` is denied on an invalid config. It now asserts `touch x` is denied and `git status` is allowed with HG-CONFIG-RECOVERY (coordinator-approved, no weakened guarantee).
- T07: the duplicated `additionalProperties` key was inside `acs`; the `false` copy contradicted the string-value rule and was the one removed.
- T08: the docs-only contract denial quoted the first log line, which could be an HG-DOC-SKIPPED line; it now quotes the first real finding.
- Workers in this repo had to verify with `target/debug/hkit`, because the installed binary predated the branch. Once this hkit is installed, a stale binary no longer locks the shell: HG-CONFIG-RECOVERY lets git, cargo and hkit doctor run.
- `crates/hkit-core/src/shell_policy.rs` is at 739/750 lines: the next shell-policy change needs a split first.
- Intermittent pty/otel test failures under load reappeared once (pass on rerun).
