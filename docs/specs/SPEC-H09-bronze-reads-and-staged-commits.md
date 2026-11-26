---
type: Spec
id: SPEC-H09
title: Bronze Reads by Shell and Staged Verify-then-Commit
description: Follow-up from the SPEC-H08 dogfood on alti. Common read-only shell utilities may read protected Bronze paths; inline interpreters stay denied with a better hint; the verify-then-commit form accepts a leading git add. shell_policy.rs is split first.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, commit-gate, dogfood, alti]
related:
  - docs/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-cli/src/hook_state.rs
updated: 2026-11-26T20:00:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
acs:
  AC-1: "A shell segment whose command is on the Bronze read list (section 3.1) may name a protected path; each segment of a pipeline is judged on its own; the listed mutating forms (sort -o, uniq with two positionals, awk with an output redirection or system( in its program, xxd -r, sed -i, find -delete/-exec, any > or >> to a protected path) are still HG-BRONZE-READONLY."
  AC-2: "An inline interpreter (python -c, bash -c, uv run python -c, ...) that references a protected path is still HG-BRONZE-READONLY, and the hint names the Read tool and a script file outside the protected path."
  AC-3: "is_verify_then_commit also accepts a leading `git add` segment (bare git; arguments limited to paths, --, -A, --all, -u), so `git add <paths> && hkit verify [--diff] [--ratchet] [--layer all] && git commit <commit args>` passes; -f, --force and any other git add flag are rejected."
  AC-4: "The SPEC-H08 allowlists move from shell_policy.rs to a new core module allowlist.rs (pure move, re-exported from shell_policy so callers do not change), and every touched file stays within 750 lines."
---

# SPEC-H09 — Bronze Reads by Shell and Staged Verify-then-Commit

> **Baseline:** `main` @ `fd24509` (SPEC-H08 merged). **Horizon:** V1. **Source:** SPEC-H08 dogfood on alti (worktree `dogfood-h06-audit`, task SPEC-003/T02, commits `493e240`, `233ef7e`). In that task's 85 hook events there were 4 denials, and two kinds of them blocked analysis instead of delivery.

## 1. Principle

Same as SPEC-H08 section 1: hooks gate deliverables, not thinking. Reading a protected source is thinking; writing to it is not allowed.

## 2. Problem

1. **Bronze reads by shell are denied.** alti protects `data/`. To understand the data, the worker ran `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk ...` and got HG-BRONZE-READONLY. `check_protected_shell_mutation` (`hkit-core/src/shell_policy.rs:456-533`) already allows `ls`, `cat`, `head`, `tail`, `grep`, `rg`, `wc`, `stat`, `file`, `test`, `sed` without `-i`, `find` without `-delete`/`-exec`, and read-only `sqlite3`. It denies everything else, including `cut`, `awk`, `sort` and `uniq`. Two `python3 -c` / `uv run python -c` reads were denied too. That is intended, since an interpreter can write, but the hint did not say how to read instead, so the worker had to improvise.
2. **The staged commit form is denied.** The worker ran `git add tests/... && hkit verify --diff && git commit -m ...` and got HG-COMMIT-STALE-TREE: SPEC-H08 accepts only the exact two-segment form. Staging first is the natural sequence.
3. **`shell_policy.rs` is at 739/750 lines**, so any policy change needs a split first.

## 3. Target Behavior

### 3.1 Bronze read list
In `check_protected_shell_mutation`, in addition to the existing read-only commands, these commands pass on protected paths: `cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum`, plus these with conditions:
- `sort`: no `-o`, `--output` or `--output=*`.
- `uniq`: at most one positional argument.
- `awk`: the program text has no `>`, `|` or `system(`, and no `-i inplace`.
- `xxd`: no `-r`.

Redirection to a protected path stays denied for every command. Each pipeline segment is judged on its own, as today.

### 3.2 Inline interpreters
They stay denied when they reference a protected path. The hint becomes: "Read the file with the Read tool, or put the reading code in a script outside the protected path and run that script."

### 3.3 Staged verify-then-commit
`is_verify_then_commit` accepts two or three segments joined by `&&`, with no other operator. The optional first segment is a bare `git add` whose arguments are paths, `--`, `-A`, `--all` or `-u`. It is followed by the existing `hkit verify` segment and the existing `git commit` segment. Every other SPEC-H08 rule (bare names, flag limits, no env prefix) is unchanged.

### 3.4 Split
`recovery_allowed`, `is_agent_memory_path`, `is_verify_then_commit` and their private helpers move to `hkit-core/src/allowlist.rs`, with their tests moving to `allowlist_tests.rs`. `shell_policy.rs` re-exports them (`pub use crate::allowlist::{...}`), so `hooks.rs`, `hook.rs` and `hook_state.rs` keep compiling unchanged.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs`, `crates/hkit-core/src/allowlist.rs` (new), `crates/hkit-core/src/allowlist_tests.rs` (moved from `shell_policy_tests.rs`), `crates/hkit-core/src/shell_policy_tests.rs` (removed), `crates/hkit-core/src/lib.rs` (`pub mod allowlist`) | AC-4 | — | `cargo test --workspace` with the same test count; `wc -l` of every touched file <= 750 |
| **T02** | `crates/hkit-core/src/shell_policy.rs` (read list, interpreter hint), `crates/hkit-core/src/bronze_tests.rs` (new, `#[path]`) | AC-1, AC-2 | T01 | `cargo test -p hkit-core` |
| **T03** | `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/allowlist_tests.rs`, `crates/hkit-cli/src/hook_state_tests.rs` (one end-to-end case through `pre_receipt_gate`) | AC-3 | T01 | `cargo test --workspace` |
| **T04** | Coordinator: `docs/tasks/SPEC-H09/*`, this spec (`status: active`, log), `docs/INDEX.md`, `CLAUDE.md` (module map: `allowlist`); rebuild and reinstall `hkit`; replay the denied alti commands | — | all | `hkit verify --layer contract`, `mise run test-all`, alti replay |

T02 and T03 run in parallel after T01 (they touch different files). Every AC is cited by a test in a `*_tests.rs` file.

## 5. Non-Goals

- No interpreter exception: `python -c` on Bronze stays denied.
- No change to Bronze write protection, transcripts or the memory carve-out.
- No new commit forms beyond the leading `git add`.

## 6. Verification on alti (T04)

Replay, against the alti dogfood worktree with the rebuilt `hkit`, the commands that were denied in SPEC-003/T02:
- `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c`: allowed.
- `python3 -c "open('data/billing/invoices.csv').read()"`: still denied, now with the new hint.
- `git add tests/integration/test_altpay_rules.py && hkit verify --diff && git commit -m x`: passes the pre-hook. Check with `hkit hook pre` only, with no real commit.
