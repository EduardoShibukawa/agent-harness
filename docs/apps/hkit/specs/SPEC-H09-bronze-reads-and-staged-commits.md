---
type: Spec
id: SPEC-H09
title: Bronze Reads by Shell and Staged Verify-then-Commit
description: Follow-up from the SPEC-H08 dogfood on alti. shell_policy.rs is split first; read-only utilities as safe as cat may read Bronze, inline interpreters stay denied with a hint on how to read instead, and the verify-then-commit form accepts a leading git add. Write-side hardening moved to SPEC-H10.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, commit-gate, dogfood, alti]
related:
  - docs/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md
  - docs/specs/SPEC-H10-closed-bronze-shell-check.md
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-cli/src/hook_state.rs
updated: 2026-11-27T01:00:00Z
horizon: V1
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs:
  AC-1: "cut, tr, paste, nl, od, column, comm, cmp, diff, jq, md5, md5sum, shasum and sha256sum join the read-only commands that may name a protected path, under the same checks as cat; each pipeline segment is judged on its own, so cut <bronze> | awk ... | sort | uniq -c passes."
  AC-2: "An inline interpreter that references a protected path is still HG-BRONZE-READONLY, and the hint names the Read tool, piping a read-only command into the interpreter, and a script file outside the protected path."
  AC-3: "is_verify_then_commit accepts exactly [hkit verify, git commit] or [git add, hkit verify, git commit] joined by &&; the git add segment is bare git with at least one argument from -A, --all, -u, --update, -- and paths (every token after -- is a path, and -- needs at least one); -f, --force, clusters and any other flag are rejected."
  AC-4: "The SPEC-H08 allowlists move to a new core module allowlist.rs and the Bronze shell check moves to a new core module bronze.rs (pure moves, re-exported from shell_policy so callers do not change), and every touched file stays within 750 lines."
---

# SPEC-H09 — Bronze Reads by Shell and Staged Verify-then-Commit

> **Baseline:** `main` @ `fd24509` (SPEC-H08 merged). **Horizon:** V1. **Source:** SPEC-H08 dogfood on alti (worktree `dogfood-h06-audit`, task SPEC-003/T02, commits `493e240`, `233ef7e`). In that task's 85 hook events there were 4 denials, and two kinds of them blocked analysis instead of delivery. **Scope note:** four review rounds (Gemini r1-r4, see SPEC-H10) found write holes in the existing Bronze check that this spec did not cause. At the owner's request, the write-side hardening moved to SPEC-H10; this spec keeps only changes that open no new kind of write.

## 1. Principle

Same as SPEC-H08 section 1: hooks gate deliverables, not thinking. Reading a protected source is thinking; writing to it is not allowed.

## 2. Problem

1. **Bronze reads by shell are denied.** alti protects `data/`. To understand the data, the worker ran `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk ...` and got HG-BRONZE-READONLY. `check_protected_shell_mutation` (`hkit-core/src/shell_policy.rs:456-524`) allows only `ls`, `cat`, `head`, `tail`, `grep`, `rg`, `wc`, `stat`, `file`, `test`, `[`, `sed` without `-i`, `find` without `-delete`/`-exec`/`-execdir`, and `sqlite3 -readonly`. Two `python3 -c` reads were denied too, as intended, but the hint did not say how to read instead.
2. **The staged commit form is denied.** `git add tests/... && hkit verify --diff && git commit -m ...` got HG-COMMIT-STALE-TREE: SPEC-H08 accepts only the exact two-segment form.
3. **`shell_policy.rs` is at 739/750 lines**, so any policy change needs a split first.

## 3. Target Behavior

### 3.1 Read-only additions
`cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum` are added to the unconditional read-only arm of `check_protected_shell_mutation`, next to `cat`. Review r1 checked on macOS and GNU that none of them can write a file or run a program through its own options; their only write paths are shell redirections, which `cat` already has, so they open no new kind of write. Known redirect gaps are SPEC-H10's. Commands that can write through their own options (`sort -o`, `uniq IN OUT`, awk programs, `xxd IN OUT`) are not added; they still work downstream in a pipeline, since a segment that does not name Bronze is not checked.

### 3.2 Inline interpreters
They stay denied when they reference a protected path. The hint becomes: "Read the file with the Read tool, or pipe a read-only command into the interpreter (`cat <path> | python3 -c ...`), or put the code in a script outside the protected path."

### 3.3 Staged verify-then-commit
`is_verify_then_commit` accepts exactly `[hkit verify, git commit]` or `[git add, hkit verify, git commit]` joined by `&&`, with no other operator; `[git add, git commit]` is rejected. The `git add` segment is bare `git add` with at least one argument, each one of `-A`, `--all`, `-u`, `--update`, `--` or a path not starting with `-`; every token after `--` is a path, and `--` needs at least one. Clusters, `-f`, `--force` and every other flag are rejected. Other SPEC-H08 rules are unchanged. Reviews r1-r3 confirmed this opens no bypass: without `-f` git refuses ignored paths (`.storage/`), the Bronze check runs on each segment before `pre_receipt_gate` (`hook.rs:353-375`), and the tree hash (`hook_state.rs:264-290`) covers staged changes.

### 3.4 Split
- `recovery_allowed`, `is_agent_memory_path`, `is_verify_then_commit` and their helpers move to `hkit-core/src/allowlist.rs`.
- `INLINE_INTERPRETERS`, `collect_protected_paths`, `path_hits_protected`, `check_protected_shell_mutation` and the private `segment_mentions_protected` move to `hkit-core/src/bronze.rs` (SPEC-H10 rewrites it there).
- `shell_policy.rs` re-exports the public and crate-visible items that callers use (`pub use` / `pub(crate) use`), so `hooks.rs`, `hook.rs` and `hook_state.rs` compile unchanged. `shell_policy_tests.rs` stays in place and keeps testing through `crate::shell_policy::`.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs`, `crates/hkit-core/src/allowlist.rs` (new), `crates/hkit-core/src/bronze.rs` (new), `crates/hkit-core/src/shell_policy_tests.rs` (one test through the re-exports, `// SPEC-H09:AC-4`), `crates/hkit-core/src/lib.rs` (`pub mod allowlist; pub mod bronze;`) | AC-4 | — | `cargo test --workspace` with the same test count plus one; `wc -l` of every touched file <= 750 |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.1, 3.2), `crates/hkit-core/src/bronze_tests.rs` (new, `#[path]`) | AC-1, AC-2 | T01 | `cargo test -p hkit-core` |
| **T03** | `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/shell_policy_tests.rs`, `crates/hkit-cli/src/hook_state_tests.rs` (one end-to-end case through `pre_receipt_gate`) | AC-3 | T01 | `cargo test --workspace` |
| **T04** | Coordinator: `docs/tasks/SPEC-H09/*`, this spec (`status: active`, log), `docs/INDEX.md` (SPEC-H09 row, SPEC-H10 draft row), `CLAUDE.md` (module map: `allowlist`, `bronze`); rebuild and reinstall `hkit`; run section 6 | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T02 and T03 run in parallel after T01 (no shared file). Every AC is cited by a test in a `*_tests.rs` file.

## 5. Non-Goals

- Bronze write-side hardening: SPEC-H10.
- No interpreter exception: `python -c` on Bronze stays denied.
- No new commit forms beyond the leading `git add`.
- No change to transcripts or the memory carve-out.

## 6. Verification (T04)

Replay, against the alti dogfood worktree with the rebuilt `hkit` and via `hkit hook pre` only (no real commit), the commands that were denied in SPEC-003/T02:
- `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c`: allowed.
- `python3 -c "open('data/billing/invoices.csv').read()"`: still denied, with the new hint.
- `git add tests/integration/test_altpay_rules.py && hkit verify --diff && git commit -m x`: passes the pre-hook.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `opencode/hy4-flash-free` (the `cent-ai/qwen3.8-flash-free` daily pool was used up) |
| 2 | T02, T03 in parallel | `opencode/hy4-flash-free` |
| 3 | T04 (coordinator) | — |

Spec reviews before execution: Gemini `gemini-4-hydrogen` r1 FAIL (5 P0), r2 FAIL (4 P0), r3 FAIL (5 P0), r4 FAIL (3 P0). Every P0 was a write hole in the existing Bronze check, not in this spec's changes; at the owner's request the hardening moved to SPEC-H10 (draft), and the remaining scope (split, safe read additions, hint, leading `git add`) was confirmed sound by r1-r4.

Issues found during execution:

- T01: the move was checked line by line against the removed code (only `//!` headers and imports differ); test count 337 -> 338.
- T02, T03: no review fixes needed; test count 338 -> 346 after both merges (T02 +5, T03 +3).
- The hook denied two coordinator heredocs (a commit message and a review brief) because a line mentioned a Bronze name: heredoc lines are split into segments. Workaround: write the text to a file. Tracked as a known false denial in SPEC-H10 section 3.1.
- Section 6 replay on the alti dogfood worktree with the reinstalled `hkit` (`hkit hook pre` only): the pipeline is allowed; `python3 -c` is HG-BRONZE-READONLY with the new hint; on a tree made dirty by one temporary untracked file, `git add <file> && hkit verify --diff && git commit -m x` is allowed while `git commit -m x` and the `git add -f` form get HG-COMMIT-STALE-TREE; the file was removed and the tree is clean again. Checks: `cargo test --workspace` 346 passed, `mise run test-all` and `mise run ci-gate` exit 0, `hkit verify --layer contract` PASS.
- The `HG-NO-SLEEP-POLL` hook also blocks Monitor until-loops, so the coordinator waited for worker mail instead of polling.

