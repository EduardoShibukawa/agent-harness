---
type: Spec
id: SPEC-H40
title: Bronze Gate Precision (own workspace and read-only shell forms)
description: "HG-BRONZE-READONLY was right in only 3 of 19 decided samples (SPEC-H37). After review r1 showed that allowing `cd` and `for` loops opens bypasses, this spec only does the safe part: Antigravity's own brain/<uuid> artifacts via file tools (host- and session-checked), two parser bugs (sqlite3 redirect stripping, git --git-dir), and a better deny hint for `cd`/`for` so agents switch to absolute read-list commands."
rag_index: false
tags: [spec, bronze, safety, precision, hooks, false-positives, subtraction]
related:
  - docs/INDEX.md
  - docs/specs/SPEC-H37-feature-catalog-and-usage-signal.md
  - docs/reports/2026-12-01-feature-usage-signal.md
  - crates/hkit-core/src/bronze.rs
  - crates/hkit-core/src/bronze_git.rs
  - crates/hkit-core/src/allowlist.rs
  - crates/hkit-core/src/hooks.rs
  - crates/hkit-core/src/lib.rs
  - crates/hkit-cli/src/hook.rs
  - AGENTS.md
created: 2026-12-01T00:00:00Z
updated: 2026-12-01T00:00:00Z
horizon: V2
adrs: [ADR-H04]
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H40 — Bronze Gate Precision

> **Baseline:** `EduardoShibukawa/spec-h37-h39-features` @ `8fbd269` (installed hkit `4c4a3b0`). **Owner decision (2026-12-01):** a narrow own-workspace exception in AGENTS.md invariant 1, plus fixes for read-only misreads. `HG-BRONZE-READONLY` stays `safety` (never toggleable, SPEC-H38). **Scope cut after review r1:** shell `cd` and `for` loops into Bronze stay denied (allowing them opens bypasses, §1.2).

## 1. Evidence

### 1.1 False positives
SPEC-H37 sampled 20 `HG-BRONZE-READONLY` denies: TP 3, FP 16, unclear 1 (precision 0.16). Raw events (`.storage/harness/hook_events.jsonl`, 39 rows in this repo's file; the H37 report counts 55 across all inputs) show:

| Class | Examples | Handled here |
|---|---|---|
| Antigravity `write_file` to its own `~/.gemini/antigravity-cli/brain/<uuid>/…` artifacts | 12 | **AC-1** (file tools only) |
| Claude `Write` to `~/.claude/projects/<p>/memory/` | 2 (older binary) | already allowed: `hooks.rs:76-79` → `allowlist.rs:91` |
| `sqlite3 -readonly <db> ".tables" 2>&1` | 1 | **AC-2**: `bronze.rs:545` passes raw tokens (with `2>&1`) to `sqlite3_sql`, so `positionals.len() != 2` at `:361` fails; `.tables`/`.schema` are already allowed (`bronze.rs:325-330`) |
| `git --git-dir=<bronze> log` | 1 | **AC-2**: `--git-dir`/`--work-tree` must be parsed and must set `bronze_repo` (`bronze_git.rs:150`) |
| `git … ls-tree` / `cat-file` | 2 | none: older binary; `bronze_git.rs:174-176` already allows both |
| `cd <bronze>`, `for f in <bronze>/*; do …; done` | 6+2 | **AC-3**: stays denied; the deny hint tells the agent the allowed form |
| `g(){ git -C <alti> "$@"; }` | 1 | none: shell functions stay denied (call sites cannot be verified) |

### 1.2 Why `cd` and `for` stay denied (review r1, P0)
`hooks.rs:110,134-152` evaluates each `;`/`&&`/`||`/`|` segment alone. After `cd <bronze>`, a following `rm x` or `> x` does not name Bronze and would pass. A `for` loop is split at `;`, and `do cat /dev/null > "$f"` writes through a variable. Tracking cwd and loop variables across segments is a shell interpreter, not a gate. The cheaper fix is to deny and teach the allowed form.

## 2. Acceptance Criteria

- **AC-1 (Antigravity own artifacts, file tools only).** A **single-file** mutating file tool (`write_file`, `write_to_file`, `replace_file_content` and equivalents; **never `apply_patch`**, which can touch several files while `extract_target_path` (`hook_payload.rs:368-380`) sees only one) from host `antigravity` may write `~/.gemini/antigravity-cli/brain/<uuid>/<name>.md` (the path must contain the `.gemini/antigravity-cli/brain` components, not a bare `brain/`) (exactly one path segment after `<uuid>`) or `brain/<uuid>/scratch/<name>` (exactly one segment after `scratch`), when: `<uuid>` is UUID-shaped; no `..` (checked **before** any path collapse); no trailing `/`; the lowercased name does not end in `.jsonl`, `.pb`, `.db`, `.sqlite` and does not start with `conversation` or `transcript`. Host reaches `evaluate_pre` through a new `host` field on `PreToolInput` (`crates/hkit-core/src/lib.rs:101-108`), set by `crates/hkit-cli/src/hook.rs` from the existing `is_antigravity(host, payload)` check (`hook.rs:233-244,623-664`); missing host means no exception. `is_agent_memory_path` (`allowlist.rs:91`) also lowercases before its `.jsonl` check. The ETL reads only `brain/<uuid>/transcript.jsonl` and `.system_generated/logs/transcript.jsonl` (`data-ml/src/hkit_data/connectors.py:314-325`), so these artifacts cannot poison Silver/Gold; a test asserts the allowed names never match those two.
- **AC-2 (Two parser bugs).** (a) `sqlite3` is checked on redirect-stripped args (same helper `bronze_git.rs:100` uses), so `sqlite3 -readonly <db> ".tables" 2>&1` is allowed; dot-command args containing `\n`, `\r` or `;` are denied. (b) `bronze_git.rs` parses `--git-dir=<p>`, `--git-dir <p>`, `--work-tree=<p>`, `--work-tree <p>`, and each sets `bronze_repo |= path_hits_protected(p)`, so `git --git-dir=<bronze> log` is allowed and `git --git-dir=<bronze> commit`/`add`/`reset` are denied (today only `-C` sets it, so `:164,180` would let `add`/`commit` through once `--git-dir` stops being an outright deny). `-c` and `--exec-path` stay denied (`:153`).
- **AC-3 (Teaching deny hint).** When the denied segment's head is `cd`, `pushd` or `for` and it names Bronze, the hint is chosen **before** the non-plain branch (`bronze.rs:455`) so `for f in $(ls <bronze>)` gets it too, and the remediation says exactly what works instead: "Use absolute paths with read-list commands (`ls <path>`, `cat <path>`, `grep -r <pat> <path>`, `find <path> …`); `cd` and loops into Bronze are not allowed." Decision and rule stay `deny` / `HG-BRONZE-READONLY`.
- **AC-4 (Nothing real gets through + docs).** A frozen negative suite (`tests_frozen`, RED first) stays deny: `cd <bronze> && rm x`; `cd <memory> && rm ../x.jsonl`; `for f in <bronze>/*; do cat /dev/null > "$f"; done`; `for f in <bronze>/*; do echo $(rm "$f"); done`; `g(){ git -C <bronze> "$@"; }; g commit`; `git --git-dir=<bronze> commit -m x`; `git --work-tree=<bronze> add .`; `sqlite3 <db> "delete from t"`; `sqlite3 -readonly <db> ".tables; .shell rm x"`; Antigravity file tool to `brain/<uuid>/conversation.pb`, `brain/<uuid>/Transcript.JSONL`, `brain/<uuid>/sub/x.md`, `brain/<uuid>/../<other>/x.md`; the same `.md` write from host `claude` or `opencode`; any shell write (`echo x > brain/<uuid>/a.md`) from any host. Also deny: Antigravity `apply_patch` targeting `brain/<uuid>/plan.md`; `git --git-dir=<bronze> -C /tmp/ok commit` (`-C` must not clear `bronze_repo`: use `bronze_repo |= …` on `-C` too, `bronze_git.rs:150`); `brain/<uuid>/scratch/` (trailing slash). Every existing `bronze_tests.rs` case keeps its result. AGENTS.md invariant 1 names the exception in one line ("…except Antigravity's own `brain/<uuid>/*.md` and `scratch/` artifacts via file tools, and Claude's `projects/<p>/memory/`"), staying `<= 80` lines. The spec log records the new precision estimate from replaying the H37 sample offline.

## 3. Non-Goals

- No `cd`, `pushd`, loop, or shell-function allowance into Bronze (§1.2); no `while` hint.
- No session matching for the Antigravity exception: any UUID-shaped `brain/<uuid>/` folder is allowed. Residual risk: an agent writes a `.md` into another conversation's folder; the ETL never reads those files (AC-1).
- No shell write exception for any host (file tools only).
- No toggle for Bronze; no change to `protected_paths`; no inline-interpreter allowance; no change to the Medallion Bronze jail (SPEC-H12); no pi/opencode write exception.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-4 frozen suite (RED), AC-1 | `crates/hkit-core/src/lib.rs` (`PreToolInput.host`), `crates/hkit-cli/src/hook.rs` (`:233-292`, `:623-664`; 691L, keep `<= 750L`; both `parse_pre_tool_input` and `agy_pre_input` pass host), `crates/hkit-core/src/hooks.rs` (`:70-90`), `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/hook_payload.rs` (single-file tool list only), new `crates/hkit-core/src/bronze_negative_tests.rs` (frozen), every `PreToolInput` literal (incl. `shell_policy_tests.rs`) | — |
| T02 | AC-2, AC-3 | `crates/hkit-core/src/bronze.rs` (`:325-370`, `:440-573`), `crates/hkit-core/src/bronze_git.rs`, `crates/hkit-core/src/bronze_tests.rs` (or a sibling file if it would pass 750L) | T01 |
| T03 | AC-4 docs + precision replay | `AGENTS.md`, `docs/specs/SPEC-H40-bronze-precision.md` (§6 log only) | T02 |

## 5. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`; the AC-4 frozen suite unchanged since its RED commit; `hkit verify --diff --ratchet --layer all` PASS.

## 6. Log

- 2026-12-01: drafted by the top coordinator from the SPEC-H37 precision sample and the raw deny events.
- 2026-12-01: Antigravity review r1 FAIL (3 P0, 2 P1, 2 P2; `.storage/handoff/spec-h40-review-r1.md`). Scope cut instead of patching: `cd`/`for` stay denied with a teaching hint (P0-1/2), shell write exceptions removed, host plumbing + single-segment + lowercase + session-match for the Antigravity exception (P0-3), `--git-dir`/`--work-tree` set `bronze_repo` (P1-4), sqlite3 redirect-strip bug and corrected §1 facts (P1-5). Structural for a safety gate → r2 before dispatch.
- 2026-12-01: Antigravity review r2 FAIL (0 P0, 3 P1, 1 P2; `.storage/handoff/spec-h40-review-r2.md`); all r1 P0s closed. Applied by simplifying: session matching dropped (residual risk in §3), `apply_patch` excluded, hint chosen before the non-plain branch and `while` dropped, edge guards (brain components, `..` before collapse, trailing `/`, `-C` cannot clear `bronze_repo`). Narrow → dispatch without r3 (memory `spec-review-loop-cap`).
