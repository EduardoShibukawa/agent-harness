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
status: active
delivery: implemented-unverified
acs:
  AC-1: "PreToolUse segments only the first line of a single inert heredoc command (section 3.1: one heredoc, its operator and quoted delimiter ending line 1, its exact closing line last, a clean operator line, and a last segment headed by cat, tee, `gh pr`, `gh issue` or `git commit`); every other command, including each section 2 and section 3.1 bypass case, is segmented unchanged as today."
  AC-2: "For a segment that passes SPEC-H10 3.2 steps 1-4 and whose program (section 3.2) is pytest, vitest, cargo, or gh followed by pr or issue, the values of that program's text flags (never a redirect token, never after `--`) are removed and the mention check is recomputed; when the reduced segment names no protected path, the Bronze check returns None; every other segment keeps today's behavior."
---

# SPEC-H11 — Fewer Bronze False Denials and Root Format Drift

> **Baseline:** `main` @ `d70dc30` (SPEC-H10 merged). **Horizon:** V1. **Source:** SPEC-H10 section 3.1 "Known false denials" and the SPEC-H10 handoff open items. **Reviews (Gemini):** r1 `ctx_f8ddfb808703` FAIL 6 P0 / 3 P1 / 2 P2 (report `.storage/handoff/spec-h11-review-r1.md`: five heredoc bypasses through line continuation, an open quote, multi-line wrappers, comments and delimiter trimming; text-flag reduction eating a redirect), applied in r2 by narrowing 3.1 to a single heredoc command and moving 3.2 after the redirect steps; r2 `ctx_be1a72768b0b` FAIL 3 P0 / 1 P1 (report `.storage/handoff/spec-h11-review-r2.md`: all r1 findings closed; a single `&` and `$'...'` on line 1, `gh repo clone -u -b`, the cursor for back-to-back flags), applied in r3. The r2 P0s are narrow, so r3 goes to execution without another round (memory `spec-review-loop-cap`); the probe list and the review of the worker diffs check it.

## 1. Principle

SPEC-H10 made the Bronze check closed and accepted two classes of false denials. Both cost agents real work: commit messages and PR bodies written by heredoc or `--body`, and test filters such as `pytest -k data` in alti, whose `harness.yaml` protects the relative `data/`. This spec removes them where the shell semantics make the text inert, and nowhere else. The SPEC-H10 threat model is unchanged: a cooperative agent naming a Bronze path literally, not a sandbox.

## 2. Problem

Probed with the installed `hkit hook pre` on a scratch repo with alti's `harness.yaml` (`B` = `/Users/shibuka/Projetos/alti`), all of these are HG-BRONZE-READONLY today, and none of them writes to or executes against Bronze:
- heredoc bodies: `git commit -F - <<'EOF'` + `fix the data loader` + `EOF`; `cat > /tmp/msg <<'EOF'` + `mentions B here` + `EOF`. `split_shell_segments` splits on every newline, so each body line is its own segment with its own head (`fix`, `mentions`).
- text flags: `pytest -k data`, `uv run pytest -q tests/test_x.py -k data`, `gh pr create --title x --body 'fix data loader'`, `cargo test --features=data`.

These must stay denied: `rm -rf data`, `bash <<'EOF'` + `rm -rf data` + `EOF`, `cat <<EOF` + `$(rm -rf data)` + `EOF`, `xargs rm <<'EOF'` + `data` + `EOF`, `cat > data/x <<'EOF'` + `hi` + `EOF`, and the r1 bypasses of the first draft (`B` written out; each runs the body or writes Bronze in bash):
- `cat <<'EOF' \` + `> B/x` + `hi` + `EOF` and `cat <<'EOF' \` + `| bash` + `rm -rf B` + `EOF` (line continuation);
- `cat <<'EOF'; eval "` + `rm -rf B` + `EOF` + `"` (a quote left open on the operator line);
- `{` + `cat <<'EOF'` + `rm -rf B` + `EOF` + `} | bash`, and `$(` + `cat <<'EOF'` + `rm -rf B` + `EOF` + `)` (multi-line wrappers);
- `cat # <<'EOF'` + `rm -rf B` + `EOF` (the operator is a comment);
- `cat <<EOF` + `EOF ` (trailing space) + `cat <<'X'` + `EOF` + `rm -rf B` + `X` (bash does not trim a closing line);
- `cat '<<' ; bash <<'EOF'` + `rm -rf B` + `EOF` (a quoted `<<` in another segment);
- `pytest -k >B/x foo` and `cargo test -F 2>data/x` (a redirect right after a text flag);
- r2: `cat & bash <<'EOF'` + `rm -rf B` + `EOF` (single `&`), `cat $'\'' ; bash -s \' <<'EOF'` + `rm -rf B` + `EOF` (ANSI-C quote), `gh repo clone o/r -u -b B/x` (`-u` takes `-b` as its value), `gh pr create -t -b data/x` (`-b` is the title).

Separately, `uv run ruff format --check .` at the root reports 22 files (17 `.py`, 5 `specs/*.md`) as unformatted.

## 3. Target Behavior

### 3.1 Inert heredocs (`shell_policy.rs`, `hooks.rs`)
A new `pub fn strip_inert_heredoc(cmd: &str) -> &str` in `shell_policy.rs` returns only the first line of `cmd` when `cmd` is a **single inert heredoc command**, and `cmd` unchanged otherwise. `evaluate_pre_tool_use` in `hooks.rs` segments `strip_inert_heredoc(cmd)` instead of `cmd`; `detect_cli_secret_exposure` still gets the full `cmd`. `split_shell_with`, `tokenize_shell`, `find_command_head` and the loop guard's `strip_heredoc_bodies` (hkit-cli, different purpose) are not changed.

Split `cmd` on `\n` into lines, removing at most one trailing `\r` from each, and drop trailing empty lines. `cmd` is a single inert heredoc command when all of these hold; any doubt means "not inert", which keeps today's behavior:
1. **Shape.** There are at least two lines. Line 1 is the **operator line**; the last line is the **closing line**; the lines between are the body. Nothing comes before the operator line or after the closing line, so no wrapper (`{`, `(`, `$(`, `if`, `while`, `} | bash`, `)`) can enclose the heredoc.
2. **Clean operator line.** Scan line 1 left to right with single quotes, double quotes and backslash escapes (a backslash outside single quotes escapes the next character). It must end outside any quote and not with an escaping backslash (no open quote, no line continuation). Outside quotes and escapes it must contain exactly one `<<`, no `<<<`, and none of `|`, `(`, `)`, `{`, `}`, backtick, no `#` at the start of the line or right after whitespace, `;` or `&` (a comment), and no `&` that is neither part of `&&` nor right after `>` (a single `&` runs a background command that `split_shell_segments` does not split off: `cat & bash <<'EOF'`). Outside single quotes and escapes it must contain no `$` (so neither `$'...'`, whose `\'` this scanner cannot follow, nor any expansion).
3. **Quoted delimiter ending the line.** Right after that `<<` comes an optional `-`, optional spaces or tabs, then the delimiter: `'W'`, `"W"` or `\W` with `W` matching `[A-Za-z0-9_.-]+` (quoted, so bash does not expand the body), then only optional spaces or tabs up to the end of the line. A bare `W` is not inert.
4. **Exact closing line.** The closing line equals `W` exactly (for `<<-`, after removing leading tabs; never trimming spaces or trailing whitespace), and no body line equals `W` under the same comparison.
5. **Text sink.** Split line 1 with `split_shell_segments` and take the **last** segment (the heredoc's, since the delimiter ends the line and there is no pipe). Its head (`tokenize_shell` + `find_command_head`) is `cat` or `tee`, or is `gh` with `pr` or `issue` as the next token, or is `git` with `commit` as the next token.

Line 1 is still segmented and checked as before, so `cat > data/x <<'EOF'` stays denied by its redirect, `tee data/x <<'EOF'` by the read list, and `rm -rf data && cat <<'EOF'` by its first segment.

### 3.2 Text flags (`bronze.rs`)
In `check_protected_shell_mutation`, right after SPEC-H10 3.2 step 4 (Bronze executable) and before step 5 (git), so the segment is already plain, has no redirect in its head, no output redirect to a protected path and no Bronze executable, find the **program** among the lexer token texts: start at the head index `cmd_idx`; if the head is `uv` or `poetry` and the next token is `run`, move two tokens on; if the head is `python` or `python3` and the next token is `-m`, move two on; if the head is `npx`, `bunx` or `uvx`, move one on. When that index is past the last token, there is no program and no reduction (use `.get`, never index). The program name is the final `/` component of that token. Its **text flags**:

| Program | Text flags |
|---|---|
| `pytest` | `-k`, `-m` |
| `vitest` | `-t`, `--testNamePattern` |
| `cargo` | `-F`, `--features` |
| `gh`, only when the next token is `pr` or `issue` | `-t`, `--title`, `-b`, `--body` |

The scan window is the lexer tokens after the program up to, not including, the first token equal to `--` (or the end). Walk the window left to right with a cursor `i`: when `window[i]` equals a text flag and `window[i + 1]` exists and is not a redirect, mark `window[i + 1]` as a **text value** and advance by two (the consumed value is never read as a flag, so in `-t -b data/x` the `-b` is the title and `data/x` stays); otherwise, when `window[i]` starts with a short text flag and is longer (`-kdata`) or starts with a long text flag followed by `=` (`--body=...`), mark it a text value; then advance by one. A lexer token with `unquoted_redirect(token).is_some()` is never a text value. Remove every text value, and recompute `names_protected` on the remaining lexer token texts, using those texts joined by single spaces as the raw segment. When that is false, return `None`. In every other case the check goes on exactly as in SPEC-H10. A non-plain segment is denied at step 1 before this point, so `gh pr create --body "$(rm -rf data)"` stays denied.

### 3.3 Root format drift
Run `uv run ruff format .` at the repo root (ruff `>=0.17.6`, the root `pyproject.toml` pin) and commit the result as is. No hand edits; `data-ml/` is already clean and out of scope.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs` (3.1), `crates/hkit-core/src/hooks.rs` (one call site), `crates/hkit-core/src/shell_policy_tests.rs` | AC-1 | — | `cargo test -p hkit-core` |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.2), `crates/hkit-core/src/bronze_tests.rs` | AC-2 | — | `cargo test -p hkit-core` |
| **T03** | The files `uv run ruff format .` rewrites (22 today; tool output, so the 5-file limit does not apply) | — (a chore: `uv run ruff format --check .` is already a `harness.yaml` verify command) | — | `uv run ruff format --check . && uv run ruff check .` and root `uv run pytest -q` |
| **T04** | Coordinator: `docs/tasks/SPEC-H11/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; run section 6; remove the merged SPEC-H09/H10 child worktrees; record in SPEC-H08 T00 that a Claude worker was probed (dispatch `ctx_9746a65a8ce7`: `structworker_` handle, AskUserQuestion denied) | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T01, T02 and T03 touch disjoint files and run in parallel.

## 5. Non-Goals

- No change to the SPEC-H10 threat model, read list, read-only git, or the lexer.
- No general text-flag knowledge: only the four programs in 3.2. These stay denied when they name a protected path, and the hint still applies (write the text to a file, use `--body-file` or `git commit -F <file>`): `pytest data` (positional), `git -C r commit -F - <<'EOF'` (`commit` must follow `git`), unquoted-delimiter heredocs, two heredocs in one command, a heredoc followed by more commands, and `git commit -m "$(cat <<'EOF' ... EOF)"` (the `$(` makes the segment non-plain).
- No change to the SPEC-H09 staged commit allowlist: `is_verify_then_commit` rejects any `<` or newline, so `git add ... && hkit verify --diff && git commit -F - <<'EOF'` passes the Bronze check but still meets the commit gate (HG-COMMIT-NO-RECEIPT without a fresh receipt). Write the message to a file and use `git commit -F <file>`.
- No change to the loop guard's heredoc handling.
- OS-level read-only Bronze is a separate spec (SPEC-H12).

## 6. Verification (T04)

With the rebuilt `hkit`, via `hkit hook pre` on the scratch repo with alti's `harness.yaml`: every "denied today" case in section 2 is allowed, every "must stay denied" case is HG-BRONZE-READONLY, and the SPEC-H10 40-case probe list still passes 40/40.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T03 | `opencode/hy4-flash-free` |
| 2 | T01, T02 (parallel) | `opencode/hy4-flash-free` |
| 3 | T04 (coordinator) | — |

Spec reviews before execution: two Gemini `gemini-4-hydrogen` rounds. r1 found structural heredoc bypasses, so 3.1 was rewritten; r2 found three narrow P0s, applied in r3, which went to execution without another round.

Issues found during execution:

- T03: 22 files reformatted; the coordinator compared the AST of all 17 `.py` files before and after (identical); `ruff check` and root `pytest -q` (112 passed, 74 skipped) unchanged.
- T01 is stricter than 3.1 in one place: a heredoc with an empty body is not inert (it needs at least one body line). It only keeps a denial that names nothing, so it was accepted.
- Section 6: probing showed the staged commit form with a heredoc still meets the commit gate (pre-existing SPEC-H09 allowlist, see section 5), so `.storage/handoff/probe-h11.sh` marks the two `git commit` heredoc cases `nobronze` (any result but HG-BRONZE-READONLY).
- Section 6 result: on the merged release build, `probe-h10.sh` 40/40 and `probe-h11.sh` 33/33 (every r1/r2 bypass denied, every target false denial allowed); reinstalled as `~/.local/bin/hkit`. `cargo test --workspace` 371 passed.
- Also recorded here (T04): a dispatched Claude worker (`ctx_9746a65a8ce7`) carries an `ORCA_TERMINAL_HANDLE` starting with `structworker_` and its AskUserQuestion was denied with HG-HEADLESS-NO-QUESTION; SPEC-H08 T00 now says so.
