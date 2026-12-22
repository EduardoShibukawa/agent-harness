---
type: Spec
id: SPEC-H50
title: verify --diff Compares Against the Worktree's Own Base
description: "Make the branch-commit half of verify's changed-path set start from the base the worktree was created from (Orca's branch.<name>.base), then main, then origin/main, so workers on a stacked branch stop tripping HG-BRONZE-OS-NESTED-VERIFY on Seatbelt-dependent commits that the parent branch already carries and the owner already verified."
rag_index: false
tags: [spec, verify, bronze-os, worktrees, orca]
related:
  - docs/specs/SPEC-H42-bronze-os-layer.md
  - docs/specs/SPEC-H48-foreign-virtualenv-leak.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2]
---

# SPEC-H50 — verify --diff Compares Against the Worktree's Own Base

> **Baseline:** branch `EduardoShibukawa/analisar-estado-agent-harness` @ `d2f2a2d`. **Owner report (2026-12-08):** "the verify should look at the current path".

## 1. Context — evidence

1. **Every stacked worker is blocked.** `changed_paths_with_branch_commits` (`crates/hkit-cli/src/verify_rules.rs:53-75`, SPEC-H42 T02f) adds every file committed on `main...HEAD`. The coordinator branch carries SPEC-H48's owner-verified change to `adapters/agent_shim.ts`, which is in `SEATBELT_DEPENDENT_FILES` (`:29-40`). So every worker created from that branch fails `verify --diff` with `HG-BRONZE-OS-NESTED-VERIFY`, and its commit is refused for lack of a receipt. SPEC-H47 T01 and T02 both hit this on 2026-12-08, although neither touches a Seatbelt-dependent file.
2. **The real base is recorded.** Orca writes the creation base into git config: `branch.EduardoShibukawa/h47-t02.base = refs/heads/EduardoShibukawa/analisar-estado-agent-harness`, and the same for every worker branch (`h45-t01` … `h49-t02`). Top-level branches record `refs/remotes/origin/main`.
3. **The safety property is kept.** H42 T02f added the committed half so an agent could not commit a Seatbelt change and then verify clean. With the worktree's base, any Seatbelt change the agent makes, committed or not, is still in the set. Only changes that predate the worktree (verified when they were made) drop out. `HG-BRONZE-OS-NESTED-VERIFY` is a guardrail against accidental nested verification, not a hard boundary against a malicious agent with `.git` write access; `diff_base` strictly validates the base (refs/heads or refs/remotes only, no leading `-`, peeled to a commit OID with `--end-of-options`, merge-base with HEAD required) and passes only the OID to `git diff`, after `--end-of-options`. Adversarial review `ctx_b507e3fe1dd9` found the flag-injection path this closes.

## 2. Design Gate (deepest-module plan)

1. **One resolver** in `crates/hkit-cli/src/verify_rules.rs`: `fn diff_base(repo) -> Option<String>`. Candidates, in order, keep the first that `resolve_base_commit` turns into a commit OID sharing a merge-base with HEAD:
   1. `git config --local --get branch.<current>.base` (validated, see §1.3), where `<current>` comes from `git symbolic-ref --quiet --short HEAD` (skipped on a detached HEAD);
   2. `main`;
   3. `origin/main`.
2. `changed_paths_with_branch_commits` uses `diff_base` instead of its inline `["main", "origin/main"]` list. Nothing else changes: the uncommitted set, `nested_verify_changed` and `SEATBELT_DEPENDENT_FILES` are untouched.
3. **Untouched:** `contract.rs` keeps its own `contract_base` default of `main` (RED-commit lookup has its own semantics; a separate spec if wanted).

## 3. Acceptance Criteria

- **AC-1 (base resolution).** Unit tests in `crates/hkit-cli/src/verify_rules_tests.rs` (`// SPEC-H50:AC-1`), each in a temp git repo:
  - Branch `p` from `main` commits `adapters/agent_shim.ts`; branch `w` is created from `p` with `branch.w.base=refs/heads/p`. On `w` with no new changes, `changed_paths_with_branch_commits` does **not** contain `adapters/agent_shim.ts`. The same repo without the config key **does** contain it (fallback to `main`).
  - On `w`, editing `adapters/agent_shim.ts` (uncommitted, and also after committing it) **does** put it in the set.
  - A `branch.w.base` that points to a missing ref falls back to `main`.
  - A detached HEAD falls back to `main`.
- **AC-2 (nested gate end to end).** A test (`// SPEC-H50:AC-2`) drives `nested_verify_changed(&changed_paths_with_branch_commits(repo), Some(true))`:
  - it is `false` on the clean worker branch of AC-1;
  - it is `true` after the worker edits a Seatbelt-dependent file.

## 4. Non-Goals

- No change to `SEATBELT_DEPENDENT_FILES`, the nested probe, the receipt or commit gates, or `contract.rs`.
- No new flag or env var.

## 5. Tasks

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 | `crates/hkit-cli/src/verify_rules.rs`, `crates/hkit-cli/src/verify_rules_tests.rs` | — |

The T01 diff gets an adversarial Antigravity review before merge, because it narrows a Bronze OS safety check.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

With this change, the last command passes inside a worker sandbox on a branch whose Seatbelt changes predate it.

## 7. Log

- 2026-12-08: drafted by the coordinator after SPEC-H47 T01/T02 workers were blocked by H48's owner-verified `agent_shim.ts` commits.
