---
type: Spec
id: SPEC-H10
title: Closed Bronze Shell Check
description: The Bronze shell check becomes a closed procedure (detect any literal mention, require a plain segment, deny writes and execution, allow only a read list with flag grammars and read-only git), closing the write holes found while reviewing SPEC-H09.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, security]
related:
  - docs/specs/SPEC-H09-bronze-reads-and-staged-commits.md
  - crates/hkit-core/src/bronze.rs
updated: 2026-11-27T07:00:00Z
horizon: V1
adrs: [ADR-H04]
status: active
delivery: implemented-unverified
acs:
  AC-1: "A segment that names a protected path (section 3.1) is HG-BRONZE-READONLY when it breaks the plain-segment rule, starts its head with a redirect, redirects output to a protected path, or runs an executable under a protected path; every case in section 2 is denied."
  AC-2: "A segment that names a protected path is allowed only when its head is on the read list (section 3.3) and its arguments fit that command's rule, with options recognized anywhere before --; every other head, including awk, rg, tar, cp, dd and wrappers such as /usr/bin/env, env -S, nice or timeout, is HG-BRONZE-READONLY with a hint to read with cat and pipe; each pipeline segment is judged on its own."
  AC-3: "INLINE_INTERPRETERS also lists eval, exec, source, dash, ksh, fish, csh, tcsh, ash, mksh, and a segment whose head is an interpreter and that names a protected path is HG-BRONZE-READONLY with the SPEC-H09 interpreter hint."
  AC-4: "A git segment that names a protected path is allowed only as a bare git head with no env prefix, globals limited to one -C <dir> and --no-pager, and a subcommand from status, log, diff, show, rev-parse, ls-files, grep, describe, blame, add, commit, or worktree list / worktree add --detach <non-protected target>, without the per-subcommand flags listed in section 3.5; every other form (-c, --git-dir, --work-tree, --attr-source, GIT_* prefixes, checkout, restore, rm, clean, archive, ...) is HG-BRONZE-READONLY; the existing check_git_segment rules still apply first; when the collapsed -C dir hits a protected path, add and commit are denied too."
---

# SPEC-H10 — Closed Bronze Shell Check

> **Baseline:** `main` @ `d4433e5` (SPEC-H09 merged; the Bronze check lives in `hkit-core/src/bronze.rs`). **Horizon:** V1. **Source:** split out of SPEC-H09 at the owner's request after four review rounds. **Reviews (Gemini, on the SPEC-H09 drafts that held this content):** r1 `ctx_67cdd9d8c1b7` FAIL 5 P0; r2 `ctx_313b4991268d` FAIL 4 P0; r3 `ctx_f026cb32f190` FAIL 5 P0 (threat model accepted); r4 `ctx_a6c8a600e809` FAIL 3 P0 / 3 P1 / 2 P2 (report `.storage/handoff/spec-h10-review-r4.md`), applied in r5; r5 `ctx_f49c02ced2a3` FAIL 3 P0 / 3 P1 / 2 P2 (report `.storage/handoff/spec-h10-review-r5.md`, all in git and lexing details), applied in r6; r6 `ctx_33a18fd0cc73` FAIL 4 P0 / 1 P1 / 3 P2 (report `.storage/handoff/spec-h10-review-r6.md`: relative worktree target, `-C` with `..` on add/commit, `git grep -nO`, collapse popping a program prefix), applied in r7; r7 `ctx_bdb1207fee58` FAIL 1 P0 / 0 P1 / 2 P2 (report `.storage/handoff/spec-h10-review-r7.md`: git long-option abbreviations such as `git grep --op=<cmd>`), applied in this revision (r8). At the owner's request, r8 goes to execution without another review round; the per-case tests and the review of the worker diff check it.

## 1. Principle

Invariant 1: Bronze is strictly read-only. SPEC-H08/H09 let agents read it by shell; this spec makes the write side sound for literal mentions.

**Threat model.** The hook stops a cooperative agent from writing to, or executing against, Bronze through a command that names a Bronze path literally. It is not a sandbox. Out of scope: paths built at run time (variables, `~`, `$HOME`, string concatenation), code in a script file, data flowing between pipeline segments (`find B | xargs rm`), relative writes after `cd` into Bronze, and programs a Bronze repo already configures for itself (`.git/config` drivers, filters, fsmonitor, `.git/hooks`), which the agent cannot change through the allowed forms. A real guarantee would need OS-level read-only access, a separate decision.

## 2. Problem

The Bronze check is a deny list with holes. It returns early when no whole token is a protected path, and otherwise denies only listed forms. Probed with `hkit hook pre` or traced through the code (`B` = `/Users/shibuka/Projetos/alti`; alti also protects the relative `data/` inside its repo), all of these are ALLOWED today:
- shell lexing: `cat /tmp/a & rm -rf B/x` (a single `&` is not a separator), `cat /tmp/a>B/x` (tokens split only on whitespace), `rm $'opencode.db'`, `>/tmp/cat rm -rf B/x` (the head resolves to `cat`), `echo ok # '<newline>rm -rf B/x # '` (the segmenter ignores `#` comments, so the quote hides the newline);
- redirects: `cat B/a 1>B/x`, `2> B/x`, `&>B/x`, `0<>B/b`, `{fd}>B/x`, `cat /tmp/a >| B/cat` (the segmenter splits `>|` as a pipe), `git status > B/x` (git returns before the redirect check);
- attached paths: `cp /tmp/a --target-directory=B`, `dd of=B/x`, `sort -oB/x`, `tar -cfB/x.tar /tmp/a`;
- program text: `sed -n 'w B/x'`, `sed -n 'wdata/x' /tmp/a`, `sed -n '-e1p;wdata/x' /tmp/a`, `awk '{print > "B/x"}'`, `awk '{print > "opencode.db"}' /tmp/a`;
- wrappers and shells: `env -S "rm B/a"`, `/usr/bin/env -S "rm opencode.db"`, `env -i bash -c "rm B/a"`, `nice sh -c "rm -rf data"`, `eval "rm B/a"`, `dash -c "rm B/a"`, `ksh -c "rm B/a"`;
- listed reads that write or execute: `find B -fprint B/x`, `sqlite3 -readonly B/db ".output B/x"`, `rg --pre B/evil x /tmp/f`, `rg --hostname-bin B/evil x /tmp/f`, `file -bC B/x`, `sort B/in -o B/out`;
- git without `-C`: `git diff --output=B/x`, `git archive -o B/x.tar HEAD`, `git format-patch -o B HEAD~1`, `git init B/new`, `git clone /tmp/r B/new`, `git checkout -- data/x`, `git restore data/x`, `git rm data/x`, `git clean -fd data/`, `git grep -O'rm -f' x -- data/`, `git -c 'diff.external=rm -rf B/x' diff`, `GIT_EXTERNAL_DIFF='rm -rf B/x' git diff`, `git -c 'core.fsmonitor=...' status`, `git --git-dir B/.git --work-tree B add x` (space-separated values are skipped by `scan_git_globals` without setting the repo dir), `git -C r --attr-source status checkout -- data/f`, `git -C B worktree add --detach rel_wt` (a relative target lands inside B), `git -C /Users/s/foo/../Projetos/alti add x` (`check_git_segment` does not collapse `..`), `git grep -nO<cmd> x -- data/`, and `sed -n '1p;w/Users/s/foo/../../../../Users/s/Projetos/alti/x' /tmp/in` (collapsing the whole token pops the program prefix and the leading `/`).

## 3. Target Behavior

`check_protected_shell_mutation` becomes a closed procedure: detect a mention (3.1), deny writes and execution (3.2), then allow only the read list (3.3) or read-only git (3.5). It inspects the raw segment and the unstripped tokens it receives (`&tokens[cmd_idx..]`), not only `cmd_name`. All new helpers live in `bronze.rs`; `split_shell_with`, `find_command_head`, `tokenize_shell` and `path_hits_protected` are not changed.

### 3.1 Mention
A **redirect operator** is, longest match first, `<<<`, `<<`, `>>`, `>|`, `>&`, `<>`, `>` or `<`, optionally preceded by digits `[0-9]+`. **Collapse** is a `bronze.rs` helper applied to a candidate before `path_hits_protected`: it removes empty (`//`) and `.` components and resolves `x/..` pairs lexically, keeps a leading `/` (`..` never pops past it), and keeps leading `..` of a relative path (`/Users/s/foo/../Projetos/alti/x` gives `/Users/s/Projetos/alti/x`; `../x` stays `../x`). A segment names a protected path when any of these holds:
- **a token candidate** hits `path_hits_protected` after collapse. The candidates of a token are: the token; the text after a leading redirect operator; the text after its first `=`; and, for a token that starts with `-` but not `--`, every suffix after a leading run of ASCII letters (`-cfB/x` gives `cfB/x`, `fB/x`, `B/x`);
- **the raw segment**, or a collapsed **suffix** of any token, mentions it at a word boundary (`segment_mentions_protected`, the interpreter rule). The suffixes of a token are the ones starting at index 0, at each `/`, and right after each character outside `[A-Za-z0-9._-]`; each is collapsed on its own, so a suffix that starts at `/` keeps its leading `/` (`1p;w/Users/s/foo/../../../../Users/s/Projetos/alti/x` has the suffix `/Users/s/foo/../../../../Users/s/Projetos/alti/x`, which collapses to `/Users/s/Projetos/alti/x`; `print>"foo/../data/x"` has the suffix `foo/../data/x`, which collapses to `data/x`);
- the head is `sed` and any collapsed suffix of any token, option or not, contains `w` or `W` immediately followed by the trimmed protected path (`wdata/x`, `-e1p;wdata/x`, `--expression=wdata/x`); a plain substring is not enough, so `sed -i s/a/b/ tests/test_data_loader.py` is not a mention.

No mention: the check returns `None`. **Known false denials:** a command off the read list whose words include a relative protected name (in alti, `pytest -k data`, `pytest -kdata`, `cargo test --features=data`, or `gh pr create --body "... data ..."`) is denied; pass long text through a file (`--body-file`). Heredoc bodies are split into one segment per line, so a heredoc line that mentions a protected path is denied too; write the text to a file first.

### 3.2 Deny
When the segment names a protected path, in order:
1. **Plain segment.** Lex the raw segment left to right into **lexer tokens** (split on unquoted whitespace like `tokenize_shell`, so lexer token `i` is token `i`; each knows which of its characters were quoted or backslash-escaped, so `grep \> B/a` behaves like `grep '>' B/a`) with single quotes, double quotes and backslash escapes (a backslash outside single quotes makes the next character literal, including `$` and backtick inside double quotes). Deny when: a quote is left open or the segment ends with a backslash; outside single quotes there is an unescaped `$` or backtick; outside any quotes there is a `(`, `)`, `{` or `}`; outside any quotes there is a `#` at the start of the segment or after whitespace (a comment); outside any quotes there is an `&` that is not inside a token of the form `[0-9]*>&[0-9]+` or `[0-9]*>&-` (so `2>&1` passes); or an unquoted `<` or `>` appears anywhere except as the redirect operator at the start of its token (so `1>2>B` is denied). This denies `cat a & rm B`, `cat a>B/x`, `$(...)`, `$'...'`, `<(...)`, `>(...)`, `&>`, `{fd}>` and the `#`-quote trick. Steps 2 and 3 use these lexer tokens, so a quoted `'>'` (as in `grep '>' B/a`) is an argument, not a redirect.
2. **Redirect head.** Any lexer token from index 0 up to and including the head (`cmd_idx`, after the prefixes `find_command_head` skips) starts with an unquoted redirect operator (`>/tmp/cat rm ...`, `2>/tmp/ls rm ...`, `< /tmp/x rm ...`, `env >/tmp/cat rm ...`, `FOO=1 >/tmp/cat rm ...`).
3. **Redirect target.** An output redirect (any operator except `<`, `<<`, `<<<`) whose target, the rest of the token if non-empty and otherwise the next token, hits a protected path after collapse.
4. **Bronze executable.** The head token (`tokens[0]`, unstripped, collapsed) contains `/` and hits a protected path. This also covers `>|`, which the segmenter splits so that the target becomes the next segment's head.
5. **git** goes to 3.5 (it reaches this step only after 1-4).
6. **Interpreter head:** an `INLINE_INTERPRETERS` head is denied with the SPEC-H09 interpreter hint. A flag head (`env -S` resolves to `-S`) is simply not on the read list and is denied in 3.3.

### 3.3 Read list
Then the head must be on this list and its arguments must fit its rule; anything else is denied with the hint: "Read it with a read-list command and pipe the output: `cat <path> | <cmd>`; search directories with `grep -r`." **Grammar commands** (`sort`, `uniq`, `sed`, `sqlite3`) follow GNU option rules: an option may appear anywhere before `--`; a single-letter value flag takes the rest of its cluster or the next token, and a value flag with nothing after it is denied; `-` alone is a positional; any flag outside the grammar is denied, including every `--long` option unless listed. **Negative-rule commands** (`file`, `find`) accept any argument except the listed ones.
- **No condition:** `ls`, `cat`, `head`, `tail`, `grep`, `wc`, `stat`, `test`, `[`, `echo`, `printf`, `du`, `cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum`.
- **`file`** (negative): no `--compile` or `--compile=*`, and no `C` in any token that starts with `-` but not `--`, before `--`.
- **`find`** (negative): none of `-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint`, `-fprint0`, `-fprintf`, `-fls` anywhere in `tokens[1..]` (find has no `--` terminator for primaries).
- **`sort`:** clusters of `bcCdfghiMnrRsuVz`; value flags `-k`, `-t`.
- **`uniq`:** clusters of `cdiu`; value flags `-f`, `-s`; at most one positional, counting `-` and every token after `--`.
- **`sed`:** clusters of `nEr`; at least one positional; the first positional is the program and the rest are files; the program is `ADDRp`, `/RE/p` or `Nq`, where `N` and `M` are `[0-9]+`, `ADDR` is `N`, `$`, `N,M` or `N,$`, and `RE` has no `/`. This narrows the current rule (any program without `-i`).
- **`sqlite3`:** whole-token flags, not clusters: `-readonly` (required), `-header`, `-csv`, `-json`, `-line`, `-column`, `-list`, and `-separator X`; exactly two positionals, the database and one SQL argument. The SQL argument is either exactly `.schema`, `.tables` or `.schema NAME` (`NAME` matches `[A-Za-z0-9_]+`), or a string that does not start with `.` and contains none of `writefile`, `edit`, `load_extension`, `attach`, `vacuum`, `backup` as whole words in any case (word characters `[A-Za-z0-9_]`, so `1-writefile(` matches).

Not on the list: `awk` (several ways for a program to write; downstream `cut B | awk ...` still works), `rg` (`--pre` and `--hostname-bin` run programs; this narrows the current rule), `xxd` (writes its second positional; `od` covers hex) and `tree` (`-o` writes a file).

### 3.4 Interpreters
`INLINE_INTERPRETERS` gains `eval`, `exec`, `source`, `dash`, `ksh`, `fish`, `csh`, `tcsh`, `ash`, `mksh`.

### 3.5 Read-only git
`check_git_segment` keeps running first in `hooks.rs` and is not changed. In `check_protected_shell_mutation`, a `git` head that names a protected path (after 3.2 steps 1-4) is allowed only when all of these hold; otherwise it is denied with: "Bronze is read-only: use a read-only git subcommand, or `git -C <bronze> worktree add --detach /tmp/<dir>` and work there."
- **Bare head:** the first lexer token of the raw segment is exactly `git` (no `VAR=value` prefix such as `GIT_EXTERNAL_DIFF=...` or `GIT_EDITOR=...`, no `env`, no path).
- **Globals:** the tokens between `git` and the subcommand are only `--no-pager` and at most one `-C <dir>`. Anything else (`-c`, `--config-env`, `--exec-path`, `--git-dir`, `--work-tree`, `--attr-source`, `--namespace`, `-C<dir>` attached, a second `-C`, ...) is denied. The subcommand is the first token after these globals.
- **Bronze repo:** when the collapsed `-C <dir>` hits a protected path, `add` and `commit` are denied (`check_git_segment` compares `-C` without collapsing `..`).
- **Subcommand and flags:** git accepts any unambiguous prefix of a long option, so a banned long option below also bans every token whose name (the part before `=`) is a prefix of it and is at least `--` plus one letter (`--op=cmd`, `--open-files-in-page`, `--textc`, `--ext-d`, `--out=x`); normal options such as `--oneline` are not prefixes of a banned name and pass.
  - `status`, `rev-parse`, `ls-files`, `describe`: any arguments.
  - `blame`: no `--textconv`.
  - `log`, `diff`, `show`: no `--ext-diff`, `--textconv`, `--output` or `--output=*`.
  - `grep`: no `--textconv`, `--open-files-in-pager` or `--open-files-in-pager=*`, and, before `--`, no token that starts with `-` but not `--` and contains `O` (so `-O`, `-Ocmd` and `-nOcmd` are denied; `-o`, only-matching, is fine; an attached value such as `-eOOPS` is falsely denied, write `-e OOPS`).
  - `add`, `commit`: any arguments, unless the Bronze repo rule above applies. They write only the index and history of the repo, never the Bronze files themselves.
  - `worktree list`, optionally with `--porcelain`; and exactly `worktree add --detach <target>` or `worktree add --detach <target> <commit-ish>`, where `<target>` is absolute and does not hit a protected path after collapse, and `<commit-ish>` does not start with `-` (the recovery path the hint names). Any other worktree form is denied.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/bronze.rs` (3.1, 3.2, 3.4, 3.5), `crates/hkit-core/src/bronze_tests.rs` (every section 2 case denied except the "listed reads" bullet, which T02 covers) | AC-1, AC-3, AC-4 | — | `cargo test -p hkit-core` |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.3), `crates/hkit-core/src/bronze_tests.rs` | AC-2 | T01 | `cargo test -p hkit-core` |
| **T03** | Coordinator: `docs/tasks/SPEC-H10/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; run section 6 | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T01 then T02 run in sequence (same files). AC-1 is complete after T02, which adds the section 2 "listed reads" cases (`find`, `sqlite3`, `rg`, `file`, `sort`). If `bronze.rs` would pass 750 lines, T01 may add `crates/hkit-core/src/bronze_lex.rs` for the 3.1/3.2 lexing helpers (and `lib.rs` for `mod bronze_lex;`), still within 5 files.

## 5. Non-Goals

- Everything outside the threat model in section 1.
- No change to `split_shell_with`, `find_command_head`, `tokenize_shell` or `path_hits_protected`: the plain-segment rule and the closed lists cover their gaps for Bronze. So bare `env cat B/a` stays allowed (`find_command_head` skips `env`), which is fine because `cat` reads.
- No OS-level sandbox in this spec.

## 6. Verification (T03)

With the rebuilt `hkit`, via `hkit hook pre` only: every section 2 case is HG-BRONZE-READONLY, the SPEC-H09 section 6 alti commands keep their SPEC-H09 outcome, and these reads still pass on alti: `grep -rn invoice data/`, `find data -name '*.csv'`, `file -b data/billing/invoices.csv`, `du -sh data`, `sed -n 1,5p data/billing/invoices.csv`, `sort -t, -k2 data/billing/invoices.csv`, `git log -- data/billing/invoices.csv`, `git diff data/`, `grep '>' data/billing/invoices.csv`, `git grep -o invoice -- data/`. **Accepted false denials** (hint works): `cat B/a # note`, `cat B/{a,b}.csv`, `grep x B/a &>/dev/null` (use `>/dev/null 2>&1`), `git -C B branch` / `tag`.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 (+ one review fix round) | `opencode/hy4-flash-free` |
| 2 | T02 | `opencode/hy4-flash-free` |
| 3 | T03 (coordinator) | — |

Spec reviews before execution: eight Gemini `gemini-4-hydrogen` rounds (r1-r4 on SPEC-H09 drafts, r5-r8 here). The P0 count did not fall round by round, but the P0s narrowed (shell lexing, then git globals, then git option prefixes). r8 went to execution without another round, at the owner's request.

Issues found during execution:

- T01 review: the coordinator probed the worker's `target/debug/hkit` with `hkit hook pre` and found four bypasses, two of them classes: `$` and backticks inside double quotes passed the plain-segment rule, and a partly quoted redirect operator (`">">B/x`) passed while bash writes `B/x`. Also a missing command head failed open, and token suffixes did not start at `/`. All fixed in a second worker commit.
- Spec fix during T01 review: the sed mention rule matched the protected name anywhere, which denied `sed -i` on repo files such as `tests/test_data_loader.py` in alti. It now needs `w` or `W` right before the path.
- T02: one SPEC-H09 test asserted `sort data/a.csv` is denied; under 3.3 plain `sort` is a read, so the case moved out of that test.
- Section 6: the alti dogfood worktree and its branch were removed outside this session, so section 6 ran against a scratch repo with alti's `harness.yaml` (from commit `233ef7e`). The coordinator's 40-case probe list (`.storage/handoff`, kept out of Git) passed on the merged build, reinstalled as `~/.local/bin/hkit`; on a dirty scratch tree the SPEC-H09 staged commit form still passes the pre-hook while `git commit -m x` and the `git add -f` form are denied. Checks: `cargo test --workspace` 366 passed, `mise run test-all` and `mise run ci-gate` exit 0, `hkit verify --layer contract` PASS.

