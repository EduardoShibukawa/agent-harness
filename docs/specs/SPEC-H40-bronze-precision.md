---
type: Spec
id: SPEC-H40
title: Bronze Gate Precision (own workspace and read-only shell forms)
description: "HG-BRONZE-READONLY was right in only 3 of 19 decided samples (SPEC-H37). Cut its two false-positive classes without weakening the invariant: (1) agents writing their own workspace (Claude memory via shell, Antigravity's own brain/<uuid> artifacts), (2) read-only shell forms misread as writes (cd, read-only for loops, read-only git via --git-dir/-C, sqlite3 -readonly dot-commands)."
rag_index: false
tags: [spec, bronze, safety, precision, hooks, false-positives]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/reports/2026-12-01-feature-usage-signal.md
  - crates/hkit-core/src/bronze.rs
  - crates/hkit-core/src/bronze_git.rs
  - crates/hkit-core/src/allowlist.rs
  - crates/hkit-core/src/hooks.rs
  - AGENTS.md
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H40 — Bronze Gate Precision

> **Baseline:** `EduardoShibukawa/spec-h37-h39-features` @ `8fbd269` (installed hkit `4c4a3b0`). **Owner decision (2026-12-01):** add a narrow, explicit own-workspace exception to AGENTS.md invariant 1, and fix the read-only parser misreads. `HG-BRONZE-READONLY` stays in the `safety` group (never toggleable, SPEC-H38).

## 1. Evidence

SPEC-H37 sampled 20 `HG-BRONZE-READONLY` denies: TP 3, FP 16, unclear 1 (precision 0.16). From `.storage/harness/hook_events.jsonl` (all 55 cleaned denies), the false positives fall in two classes:

| Class | Examples (count) | Code |
|---|---|---|
| **A. Own workspace** | Antigravity `write_file` to `~/.gemini/antigravity-cli/brain/<uuid>/…` (12, its own task/plan artifacts); Claude `cd`/`for` into `~/.claude/projects/<p>/memory` (6) and `Write` there (2, older binary) | file tools already exempt Claude memory: `hooks.rs:76-79` → `allowlist.rs:91` `is_agent_memory_path`; shell path has no exemption; no Antigravity exemption |
| **B. Read-only shell misread** | `cd <bronze>` (2+), `for f in <bronze>/*; do <read>; done` (2), `git --git-dir=<alti> log` / `git … ls-tree` / `git … cat-file` called "mutating" (3), `g(){ git -C <alti> "$@"; }` (1), `sqlite3 -readonly <db> ".tables"` (1) | `bronze.rs:144-160` `NO_CONDITION_READS` lacks `cd`; `bronze.rs:530-570` loop/function handling; `bronze_git.rs` (`check_read_only_git`); `sqlite3_sql` only accepts SQL text, not dot-commands |

True positives to keep blocking: `rm`/`git worktree remove` on `/Users/shibuka/Projetos/alti`, inline interpreters (`python3 -c`, `sqlite3` without `-readonly` + write SQL).

## 2. Acceptance Criteria

- **AC-1 (Own workspace, file tools and shell).** Writes are allowed only to: (a) `~/.claude/projects/<project>/memory/**` (existing `is_agent_memory_path` rules: no `..`, no `*.jsonl`, project not `memory`/`subagents`), now also for **shell** commands whose every write target is such a path; (b) `~/.gemini/antigravity-cli/brain/<uuid>/<name>.md` and `…/<uuid>/scratch/**` — **only** when the hook host is `antigravity`, `<uuid>` is a UUID, no `..`, and the file is not `*.jsonl`, `*.pb`, `*.db`, or `conversation*`. Every other path under a Bronze root keeps the current deny. Tests: allowed and denied cases for both (wrong host, `..`, `.jsonl`, sibling uuid dir with a non-`.md` file, symlink-style `brain/<uuid>/../<other>`).
- **AC-2 (Read-only shell forms).** No deny for: `cd <bronze path>` (directory change only, the rest of the segment chain still checked); `for … in <bronze glob>; do <body>; done` when every command in the body passes the existing read-list rules; `git --git-dir=<bronze>`/`git -C <bronze>` with read-only subcommands (`log`, `show`, `ls-tree`, `ls-files`, `cat-file -p/-t/-s`, `rev-parse`, `branch --list`, `status`) — `bronze_git.rs` must not label these "mutating"; `sqlite3 -readonly <db> "<dot-command>"` for `.tables`, `.schema`, `.indexes` only. Each previously-denied example in §1 class B becomes a regression test that now allows.
- **AC-3 (Nothing real gets through).** A frozen negative suite (`tests_frozen`, written first): `rm`, `mv`, `cp` into, `tee`, `>`/`>>` redirects, `sed -i`, `git worktree remove`, `git commit`/`checkout`/`reset`/`gc` on a Bronze repo, `sqlite3` without `-readonly`, `sqlite3 -readonly` with a write statement, `python3 -c`/`node -e` naming a Bronze path, a `for` loop whose body writes, a shell function whose body writes, `cd <bronze> && rm x`, and Antigravity writing to `brain/<uuid>/conversation.pb` — all still `HG-BRONZE-READONLY` deny. Plus: every existing `bronze_tests.rs` case keeps its current result.
- **AC-4 (Docs + measured effect).** AGENTS.md invariant 1 names the exception in one line ("…except each agent's own workspace: Claude `projects/<p>/memory/`, Antigravity `brain/<uuid>/*.md` and `scratch/`"), staying `<= 80` lines. Re-run `hkit-feature-usage` replaying the §1 deny events through the new decision function (offline, no live agent) and report the new precision estimate in the spec log.

## 3. Non-Goals

- No toggle for Bronze (stays `safety`); no change to `protected_paths` in `harness.yaml`.
- No allowance for inline interpreters (`python3 -c`, `node -e`, `bash -c`) on Bronze paths — they cannot be proven read-only.
- No change to the Medallion ETL's own Bronze jail (SPEC-H12).
- No pi (`~/.pi/agent/sessions`) or opencode (`opencode.db`) write exception.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-3 (RED first), AC-1 | `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/hooks.rs` (`:70-90`), `crates/hkit-core/src/bronze.rs` (shell write-target path), `crates/hkit-core/src/bronze_tests.rs`, new `crates/hkit-core/src/bronze_negative_tests.rs` (frozen) | — |
| T02 | AC-2 | `crates/hkit-core/src/bronze.rs` (`:140-160`, `:530-570`), `crates/hkit-core/src/bronze_git.rs`, `crates/hkit-core/src/bronze_tests.rs` | T01 |
| T03 | AC-4 | `AGENTS.md`, `docs/specs/SPEC-H40-bronze-precision.md` (§6 log only), `.storage/feature_usage/*` | T02 |

`bronze_tests.rs` is 592 lines: if it would pass 750, new cases go in a sibling file. `bronze.rs` (573) stays `<= 750L`.

## 5. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`; the AC-3 frozen suite unchanged since its RED commit; `hkit verify --diff --ratchet --layer all` PASS.

## 6. Log

- 2026-12-01: drafted by the top coordinator from the SPEC-H37 precision sample and the raw deny events.
