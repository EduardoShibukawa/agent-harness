---
type: Spec
id: SPEC-H11
title: Fewer Bronze False Denials and Root Format Drift
description: Quoted heredoc bodies fed to a text sink stop being parsed as commands, text-valued flags of a few known programs stop counting as Bronze mentions, and the root Python tree is brought back to ruff format.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, chore]
related:
  - docs/specs/SPEC-H10-closed-bronze-shell-check.md
  - crates/hkit-core/src/bronze.rs
  - crates/hkit-core/src/shell_policy.rs
updated: 2026-11-26T18:00:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
acs:
  AC-1: "PreToolUse segments a shell command after removing inert heredoc bodies (section 3.1): the body and closing line of a heredoc with a quoted delimiter, on an operator line with no unquoted `|`, `(` or backtick, whose segment head is cat, tee, `gh pr`, `gh issue` or `git commit`, are not segments; every other heredoc body stays segmented as today, and lines inside any heredoc body are never scanned for operators."
  AC-2: "For a plain segment (SPEC-H10 3.2 step 1) whose program (section 3.2) is pytest, vitest, cargo or gh, the values of that program's text flags are removed before the SPEC-H10 mention check; when the reduced segment names no protected path, the Bronze check returns None; values after `--` and every other program keep today's behavior."
  AC-3: "`uv run ruff format --check .` exits 0 at the repo root, with a diff that only reformats (no hand edits), and `uv run ruff check .` plus the root pytest run keep their pre-change outcome."
---

# SPEC-H11 — Fewer Bronze False Denials and Root Format Drift

> **Baseline:** `main` @ `d70dc30` (SPEC-H10 merged). **Horizon:** V1. **Source:** SPEC-H10 section 3.1 "Known false denials" and the SPEC-H10 handoff open items.

## 1. Principle

SPEC-H10 made the Bronze check closed and accepted two classes of false denials. Both cost agents real work: commit messages and PR bodies written by heredoc or `--body`, and test filters such as `pytest -k data` in alti, whose `harness.yaml` protects the relative `data/`. This spec removes them where the shell semantics make the text inert, and nowhere else. The SPEC-H10 threat model is unchanged: a cooperative agent naming a Bronze path literally, not a sandbox.

## 2. Problem

Probed with the installed `hkit hook pre` on a scratch repo with alti's `harness.yaml` (`B` = `/Users/shibuka/Projetos/alti`), all of these are HG-BRONZE-READONLY today, and none of them writes to or executes against Bronze:
- heredoc bodies: `git commit -F - <<'EOF'` + `fix the data loader` + `EOF`; `cat > /tmp/msg <<'EOF'` + `mentions B here` + `EOF`. `split_shell_segments` splits on every newline, so each body line is its own segment with its own head (`fix`, `mentions`).
- text flags: `pytest -k data`, `uv run pytest -q tests/test_x.py -k data`, `gh pr create --title x --body 'fix data loader'`, `cargo test --features=data`.

These must stay denied: `rm -rf data`, `bash <<'EOF'` + `rm -rf data` + `EOF`, `cat <<EOF` + `$(rm -rf data)` + `EOF`, `xargs rm <<'EOF'` + `data` + `EOF`, `cat > data/x <<'EOF'` + `hi` + `EOF`.

Separately, `uv run ruff format --check .` at the root reports 22 files (17 `.py`, 5 `specs/*.md`) as unformatted.

## 3. Target Behavior

### 3.1 Inert heredocs (`shell_policy.rs`, `hooks.rs`)
A new `pub fn strip_inert_heredocs(cmd: &str) -> String` in `shell_policy.rs` returns `cmd` with the body lines and the closing line of every **inert** heredoc removed; all other lines are kept unchanged and in order. `evaluate_pre_tool_use` in `hooks.rs` segments `strip_inert_heredocs(cmd)` instead of `cmd`; `detect_cli_secret_exposure` still gets the full `cmd`. `split_shell_with`, `tokenize_shell`, `find_command_head` and the loop guard's `strip_heredoc_bodies` (hkit-cli, different purpose) are not changed.

Scan the lines of `cmd` in order, tracking single quotes, double quotes and backslash escapes across lines (as `split_shell_with` does) everywhere except inside a heredoc body, which is raw text:
- An **operator** is an unquoted, unescaped `<<` that is not part of `<<<`. A line outside a body with no operator is kept.
- A line that starts inside an open quote and has an operator, a line with two or more operators, or whose delimiter is not a **word** (after `<<` or `<<-` and optional spaces: `'W'`, `"W"`, `\W` or a bare `W`, with `W` matching `[A-Za-z0-9_.-]+`), ends the scan: it and every later line are kept unchanged.
- Otherwise the operator opens a body that ends at the first later line equal to `W` after trimming trailing whitespace (and leading tabs for `<<-`). With no such line, the scan ends and every later line is kept unchanged. The body lines are never scanned for operators or quotes.
- The heredoc is **inert** when all hold: the delimiter is quoted (`'W'`, `"W"` or `\W`, so the body is not expanded); the operator line has no unquoted `|` (a pipe could feed the body to an interpreter), `(` or backtick; and the head (`tokenize_shell` + `find_command_head`) of the `split_shell_segments` segment of the operator line that contains the operator is `cat` or `tee`, is `gh` with `pr` or `issue` as the very next token, or is `git` with `commit` as the very next token. An inert heredoc's body lines and closing line are removed; a non-inert one's are kept, so each still becomes a segment as today.

The operator line itself always stays and is checked as before, so `cat > data/x <<'EOF'` is still denied by its redirect, and `tee data/x <<'EOF'` by the read list.

### 3.2 Text flags (`bronze.rs`)
In `check_protected_shell_mutation`, when `names_protected` is true and `lex_segment(raw_segment).plain` is true, find the **program** among the lexer token texts: start at the head index from `find_command_head`; if the head is `uv` or `poetry` and the next token is `run`, move two tokens on; if the head is `python` or `python3` and the next token is `-m`, move two on; if the head is `npx`, `bunx` or `uvx`, move one on. The program name is the final `/` component of that token. Its **text flags**:

| Program | Text flags |
|---|---|
| `pytest` | `-k`, `-m` |
| `vitest` | `-t`, `--testNamePattern` |
| `cargo` | `-F`, `--features` |
| `gh` | `-t`, `--title`, `-b`, `--body` |

Among the tokens after the program and before the first `--` token, a **text value** is: the token after a token equal to a text flag; a token that starts with a short text flag and is longer (`-kdata`); or a token that starts with a long text flag followed by `=` (`--body=...`). Remove every text value, and recompute `names_protected` on the remaining lexer token texts, using those texts joined by single spaces as the raw segment. When that is false, return `None`. In every other case the check goes on exactly as in SPEC-H10. A non-plain segment never gets this reduction, so `gh pr create --body "$(rm -rf data)"` stays denied.

### 3.3 Root format drift
Run `uv run ruff format .` at the repo root (ruff `>=0.17.6`, the root `pyproject.toml` pin) and commit the result as is. No hand edits; `data-ml/` is already clean and out of scope.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs` (3.1), `crates/hkit-core/src/hooks.rs` (one call site), `crates/hkit-core/src/shell_policy_tests.rs` | AC-1 | — | `cargo test -p hkit-core` |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.2), `crates/hkit-core/src/bronze_tests.rs` | AC-2 | — | `cargo test -p hkit-core` |
| **T03** | The files `uv run ruff format .` rewrites (22 today; tool output, so the 5-file limit does not apply) | AC-3 | — | `uv run ruff format --check . && uv run ruff check .` and root `uv run pytest -q` |
| **T04** | Coordinator: `docs/tasks/SPEC-H11/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; run section 6; remove the merged SPEC-H09/H10 child worktrees; record in SPEC-H08 T00 that a Claude worker was probed (dispatch `ctx_9746a65a8ce7`: `structworker_` handle, AskUserQuestion denied) | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T01, T02 and T03 touch disjoint files and run in parallel.

## 5. Non-Goals

- No change to the SPEC-H10 threat model, read list, read-only git, or the lexer.
- No general text-flag knowledge: only the four programs in 3.2. `pytest data` (positional), `git -C r commit -F - <<'EOF'` (the `git commit` sink needs `commit` right after `git`) and unquoted-delimiter heredocs stay denied when they name a protected path; the hint still applies (write the text to a file, use `--body-file`).
- No change to the loop guard's heredoc handling.
- OS-level read-only Bronze is a separate spec (SPEC-H12).

## 6. Verification (T04)

With the rebuilt `hkit`, via `hkit hook pre` on the scratch repo with alti's `harness.yaml`: every "denied today" case in section 2 is allowed, every "must stay denied" case is HG-BRONZE-READONLY, and the SPEC-H10 40-case probe list still passes 40/40.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
