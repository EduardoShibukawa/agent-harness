---
type: Spec
id: SPEC-H30
title: AGENTS.md as the Single Instruction File
description: "Make AGENTS.md the canonical agent instruction file and reduce CLAUDE.md to a one-line `@AGENTS.md` import. hkit's line budget counts the larger of the two files, a new ratchet denies an AGENTS.md + CLAUDE.md pair that is not linked by the import (opencode silently drops CLAUDE.md when both exist), and the docs-only stop gate accepts AGENTS.md. agent-harness and alti migrate. Token-neutral by design."
rag_index: false
tags: [spec, instructions, agents-md, ratchet, portability, alti]
related:
  - crates/hkit-cli/src/verify.rs
  - crates/hkit-core/src/verify.rs
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-cli/src/curate.rs
  - .storage/dogfood-h24/cache-probe/FINDINGS.md
created: 2026-11-27T23:59:00Z
updated: 2026-11-27T23:59:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`crates/hkit-cli/src/verify.rs` `collect_slop_metrics` sets `claude_md_lines` to the larger line count of the repo-root `AGENTS.md` and `CLAUDE.md` (a missing file counts 0). With `AGENTS.md` of 81 lines and `CLAUDE.md` of 1 line, the ratchet denies `HG-RATCHET-CLAUDE-MD` under the default budget of 80, and the `check_slop_ratchet` log line names the larger file (`AGENTS.md`); with `AGENTS.md` of 80 lines it allows."
  AC-2: "`crates/hkit-core/src/verify.rs` gains a pure `evaluate_instruction_files(agents: Option<&str>, claude: Option<&str>) -> Option<HookDecision>`, called from `check_slop_ratchet` before the budget ratchet. When both files exist and no line of `CLAUDE.md` satisfies `line.trim_end() == '@AGENTS.md'` (no leading whitespace, since an indented line is a code block, not an import), it returns a deny `HG-RATCHET-INSTRUCTIONS-DRIFT` whose hint says to replace CLAUDE.md with the single line `@AGENTS.md`. It returns `None` when only one file exists, or when `CLAUDE.md` contains the `@AGENTS.md` line (other Claude-only lines are allowed). `check_slop_ratchet` passes `claude = None` when `CLAUDE.md` canonicalizes to the same path as `AGENTS.md` (a symlink is accepted). The deny fails the ratchet only when `enforce` is true; otherwise it is logged and verify continues."
  AC-3: "`crates/hkit-cli/src/hook_state.rs`: the docs-only path allowlist accepts `AGENTS.md`, and `docs_only_stop_decision` applies the `claude_md_max_lines` budget to a dirty `AGENTS.md` exactly as to a dirty `CLAUDE.md`. The deny reason names the offending file (rule id `HG-STOP-DOCS-CLAUDE-MD` is kept)."
---

# SPEC-H30 — AGENTS.md as the Single Instruction File

> **Baseline:** agent-harness `main` @ `6eb1747`/`6c2b695`; alti `main` @ `f70f4d9`. **Horizon:** V2. **Owner decision (2026-11-27):** one instruction file, `AGENTS.md`, with `CLAUDE.md` as an import stub. This is **token-neutral**: it is about portability and preventing silent drift, not about cost. **Review (Gemini):** r1 `ctx_cbc1b8615b69` FAIL, 0 P0, 2 P1, 4 P2 (`.storage/handoff/spec-h30-review-r1.md`). P1: AC citations in `*_tests.rs` with a compiling RED test; an `enforce` guard plus symlink acceptance. P2: hidden consumers, anchors, the line budget and edge cases. All are applied, with no r2 (memory `spec-review-loop-cap`).

## 0. Evidence
1. **opencode 2.3.2 loads one file per directory and drops `CLAUDE.md` when `AGENTS.md` exists next to it.** From the binary: instruction discovery searches `["AGENTS.md","CLAUDE.md"]` upward (`claude` option on), then filters `basename(p) !== "CLAUDE.md" || !files.includes(join(dirname(p),"AGENTS.md"))`. So adding an `AGENTS.md` beside a full `CLAUDE.md` would make opencode workers silently stop seeing `CLAUDE.md`.
2. **Today each worker gets exactly one instruction entry** (`Instructions from: <wt>/CLAUDE.md`). This was checked on 12 captured requests (`.storage/dogfood-h24/cache-probe/out-a`). There is no duplication to remove, so no token effect is expected or claimed.
3. **Hosts:**
   - opencode and pi read `AGENTS.md`; the owner's global `~/.pi/agent/AGENTS.md` has 98 lines.
   - Claude Code reads `CLAUDE.md` and expands `@path` imports.
   - Antigravity/Gemini is **to be confirmed by the reviewer** (question Q1 below).
4. **hkit hardcodes `CLAUDE.md`:**
   - the budget collector `crates/hkit-cli/src/verify.rs:245-247`;
   - the ratchet message `crates/hkit-core/src/verify.rs:189-198`;
   - the docs-only allowlist and stop gate `crates/hkit-cli/src/hook_state.rs:392-400` and `:424-434`;
   - the curate action `crates/hkit-cli/src/curate.rs:141-146`.
5. **alti `scripts/docs_consistency.py:23`** scans `README.md` and `CLAUDE.md` for cited repo paths. After the move, it must scan `AGENTS.md`, or the path checks silently stop covering the instructions.

## 1. Questions for the reviewer
- **Q1 (answered, r1).** Antigravity discovers and loads a repo-root `AGENTS.md` natively, walking up from the cwd. No `GEMINI.md` stub is needed.

## 2. Target Behavior
### 2.1 Budget counts the canonical file (AC-1; T01)
- `collect_slop_metrics` (`verify.rs:245-247`) computes `max(lines(AGENTS.md), lines(CLAUDE.md))`.
- The name of the larger file stays in `hkit-cli`: `check_slop_ratchet` appends ` (largest: AGENTS.md)` or ` (largest: CLAUDE.md)` to its log when the decision is `HG-RATCHET-CLAUDE-MD`. A tie names `AGENTS.md`. **Do not** add a serialized field to `SlopMetrics` (`crates/hkit-core/src/lib.rs:129`), because `.storage/slop-baseline.json` must stay readable.
- `evaluate_slop_ratchet_with_budget` (`hkit-core verify.rs:189-198`): the reason becomes `"instruction file has {n} lines (budget <= {b})"` and the hint `"Trim AGENTS.md/CLAUDE.md back within budget; keep details in ARCHITECTURE.md or docs/."`. The rule id `HG-RATCHET-CLAUDE-MD` and the config key `slop_budget.claude_md_max_lines` stay unchanged (no schema churn).

### 2.2 Drift guard (AC-2; T01)
- Add the pure function to `crates/hkit-core/src/verify.rs` (687 lines; stay ≤ 750 formatted) and export it from `lib.rs` next to `evaluate_slop_ratchet`.
- `check_slop_ratchet` (`hkit-cli verify.rs:131-195`) reads both root files with `fs::read_to_string(...).ok()`. When `fs::canonicalize` of `CLAUDE.md` equals that of `AGENTS.md`, it passes `claude = None`.
- On a drift deny with `enforce == true`, it returns `(false, log)` before the budget ratchet and before writing `.storage/slop-baseline.json`. With `enforce == false` it only adds the deny line to the log and continues as today (plain `hkit verify` must not break).
- Only the repo-root files are in scope; a subdirectory `AGENTS.md` is ignored.
- The docs-only Stop gate (AC-3) checks budgets only. Drift is caught by `hkit verify --ratchet`/the contract run, not by Stop.

### 2.3 Docs-only stop gate (AC-3; T02)
- `hook_state.rs:392-400`: add `"AGENTS.md"` to the root allowlist.
- `hook_state.rs:424-434` (the file is at 736/750 lines, so keep the net change to ≤ 10 lines): loop over `["AGENTS.md", "CLAUDE.md"]`, and deny for the first dirty one over budget, naming it.
- `curate.rs:141-146`: the action text becomes `"Trim AGENTS.md/CLAUDE.md from {} to <= {} lines (move detail to docs/)."`, and the test fixture text at `curate.rs:411` follows it.

### 2.4 agent-harness migration (T03, docs only)
- `git mv CLAUDE.md AGENTS.md`, then a new `CLAUDE.md` containing exactly `@AGENTS.md` and a newline.
- In `AGENTS.md`, invariant 4 reads `` `AGENTS.md <= 80` lines (`CLAUDE.md` is the one-line `@AGENTS.md` import)``.
- Also update `ARCHITECTURE.md:13` (the tree shows `AGENTS.md` plus the `CLAUDE.md` stub), `CONVENTIONS.md:27` (rule 10 names `AGENTS.md`), `pyproject.toml:5` (`readme = "AGENTS.md"`) and `docs/INDEX.md:18` (the link points to `../AGENTS.md`).
- Leave historical specs/reports alone.

### 2.5 alti migration (T04, alti worktree, product docs)
- The same `git mv` and stub.
- `scripts/docs_consistency.py:23` becomes `DOC_FILES = [ROOT / "README.md", ROOT / "AGENTS.md", *DOCS]`.
- Repoint the known consumers to `AGENTS.md`: `README.md:139`, `CONVENTIONS.md:95` and `docs/INDEX.md:10` (the frontmatter `related:` entry). The worker also runs `git grep -n CLAUDE.md` and lists every remaining hit in its report.
- One commit on branch `spec-h30-alti`, **no push**.

## 3. Leaf Tasks
| ID | Repo | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|---|
| **T01** | agent-harness | `crates/hkit-core/src/verify.rs`, `crates/hkit-core/src/lib.rs` (export + test), `crates/hkit-cli/src/verify.rs`, `crates/hkit-cli/src/verify_tests.rs` | AC-1, AC-2 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q` |
| **T02** | agent-harness | `crates/hkit-cli/src/hook_state.rs`, `crates/hkit-cli/src/hook_state_tests.rs`, `crates/hkit-cli/src/curate.rs` | AC-3 | — | same as T01 |
| **T03** | agent-harness | `AGENTS.md` (moved), `CLAUDE.md` (stub), `ARCHITECTURE.md`, `CONVENTIONS.md`, `pyproject.toml`, `docs/INDEX.md` | — | T01, T02 merged + `mise run install` | `hkit verify --layer contract` and `hkit doctor --repo .` exit 0; `wc -l CLAUDE.md` = 1 |
| **T04** | alti | `AGENTS.md` (moved), `CLAUDE.md` (stub), `scripts/docs_consistency.py`, `README.md`, `CONVENTIONS.md`, `docs/INDEX.md` | — | T03 | `mise run lint` exits 0 and `hkit verify` PASS |

- T01 and T02 touch disjoint files and run in parallel (wave 1); T03 then T04 (wave 2).
- **Model:** `cent-ai/deepseek-v4.1-flash-free`, falling back to `opencode/hy4-flash-free` (`--retry-of`).
- **Briefs** inline each task's ACs and `file:line` anchors (memory `worker-task-size-and-brief`). Every task is sized ≤ ~70 calls.
- **Citations and RED** (review r1 P1-1). `is_test_path` accepts only `*_tests.rs`, so `// SPEC-H30:AC-1` and `// SPEC-H30:AC-2` go in `crates/hkit-cli/src/verify_tests.rs`, and `// SPEC-H30:AC-3` in `crates/hkit-cli/src/hook_state_tests.rs`.
  - The `test(SPEC-H30 Tnn): RED` commit must **compile** and fail on an assertion. It drives the behaviour only through symbols that already exist (`collect_slop_metrics`, `check_slop_ratchet`, `docs_only_stop_decision`), never the new `evaluate_instruction_files`.
  - A core unit test of `evaluate_instruction_files` in `lib.rs` is extra, not a substitute.
- `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` applies to the tests too: no `.unwrap()`, `.expect()` or `panic!()`.
- T04 has no `docs/tasks/` file; its brief carries the frontmatter. Its worktree is created with `--setup skip`, then `mise trust && mise run sync && mise run web-install`.

## 4. Non-Goals
- No token or prompt change, no A/B round, and no change to the blind prompt (sha1 `637b703`).
- No rename of `slop_budget.claude_md_max_lines`, `HG-RATCHET-CLAUDE-MD`, `HG-STOP-DOCS-CLAUDE-MD` or `SlopMetrics.claude_md_lines`.
- No change to `harness/ab_test.py` prompts or eval goldens, nor to historical docs under `docs/specs`/`docs/reports`.
- No global files: `~/.claude`, `~/.config/opencode` and `~/.pi` stay untouched, and Bronze stays read-only.
- No push or PR to alti without the owner.

## 5. Verification
1. **Merge and reinstall.** Merge T01 and T02, run `mise run install`, then `mise run test-all`, `mise run ci-gate` and `hkit verify --layer contract`.
2. **Live checks in a scratch git repo with the installed hkit:**
   - an 81-line `AGENTS.md` makes `hkit verify --layer contract` deny `HG-RATCHET-CLAUDE-MD`;
   - a full `CLAUDE.md` next to `AGENTS.md` makes it deny `HG-RATCHET-INSTRUCTIONS-DRIFT`;
   - with the `@AGENTS.md` stub it passes.
3. **After T03/T04:**
   - In a scratch alti worktree, one `opencode --standalone run` through the capture proxy (`.storage/dogfood-h24/cache-probe/`) shows exactly one instruction entry, `Instructions from: <wt>/AGENTS.md`, whose content matches the old `CLAUDE.md` byte for byte.
   - A new Claude Code session in agent-harness loads the AGENTS.md content through the import.
4. **Closeout (coordinator).** Set `status: active` and update the `docs/INDEX.md` row once the PR is approved.
5. **Process.** Check `pgrep -fl 'opencode.real serve --service'` before each wave, on each `worker_done` and after; no non-standalone `opencode` CLI runs while workers are live.

## 6. Execution Log
- 2026-11-27: spec drafted (`f356c0c`); Gemini review r1 FAIL (0 P0, 2 P1, 4 P2) in `.storage/handoff/spec-h30-review-r1.md`; all findings applied in this spec and in the coordinator briefs `.storage/handoff/h30-briefs/T01.md`/`T02.md` (no r2, memory `spec-review-loop-cap`). `hkit verify --layer contract` PASS [blake3:355093e5134e].
- 2026-11-27 (wave 1): T01+T02 dispatched on `opencode/hy4-flash-free` (deepseek-v4.1-flash-free no longer offered by Cent AI), worktrees `h30-t01`/`h30-t02` @ base `9a218de`, run `run_d690061d84ba`. T02 succeeded: RED `e4f8d41` + GREEN `3417d0c`, done_when green, `hook_state.rs` 739/750. T01 succeeded: RED `0084772` + GREEN `19db977`, done_when green; net +113 LOC vs ≤100 target, accepted; `lib.rs` untouched since the glob re-export already exposes the helper. Merged into `spec-h30` (`81c5dcd`, `5bcf0e3`); full gates green in the merged branch (test-all incl. 365 data-ml, ci-gate PASS, contract `9b48ae8e6668`).
- 2026-11-27 (wave 2): T03 (`ctx_fa4750ec8ed5`) DONE: `71d9e55` docs-only migration (AGENTS.md 40L, CLAUDE.md stub 1L, 6 owned files; contract PASS `bee98ebbe691`, doctor ok; 111 remaining `git grep CLAUDE.md` hits are historical/code by design). Worker idled without reporting after its first commit; coordinator prompted it via `send` and it emitted `worker_result/1`. Merged (`spec-h30`); re-verified contract PASS `aedc5dc3c6db`. T04 (alti, `ctx_f2bace749821`) DONE: `cc21abb` on `EduardoShibukawa/h30-t04`, local branch `spec-h30-alti` created at it, **not pushed**; AGENTS.md byte-identical to old alti CLAUDE.md (78L), stub ok, `mise run lint` exit 0, `hkit verify` PASS `9ca315e1e828` (coordinator re-ran independently). Cosmetic follow-up (out of spec scope): alti `AGENTS.md:1` title still reads "# CLAUDE.md — working on…"; remaining grep hits are governance docs, left by design.

