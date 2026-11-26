---
type: Spec
id: SPEC-H10
title: Closed Bronze Shell Check
description: The Bronze shell check becomes a closed procedure (detect any literal mention, require a plain segment, deny writes and execution, allow only a read list with flag grammars), closing the write holes found while reviewing SPEC-H09.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, security]
related:
  - docs/specs/SPEC-H09-bronze-reads-and-staged-commits.md
  - crates/hkit-core/src/bronze.rs
updated: 2026-11-26T23:30:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
acs:
  AC-1: "A segment that names a protected path (section 3.1) is HG-BRONZE-READONLY when it breaks the plain-segment rule, redirects output to a protected path, or runs an executable under a protected path; every case in section 2 is denied, and git segments get the same three checks before their existing path."
  AC-2: "A segment that names a protected path is allowed only when its head is on the read list (section 3.3) and its arguments fit that command's grammar, with options recognized anywhere before --; every other head, including awk, rg, tar, cp, dd and wrappers such as env, nice or timeout, is HG-BRONZE-READONLY with a hint to read with cat and pipe; each pipeline segment is judged on its own."
  AC-3: "INLINE_INTERPRETERS also lists eval, exec, source, dash, ksh, fish, csh, tcsh, ash, mksh, and a segment whose head is an interpreter or a flag and that names a protected path is HG-BRONZE-READONLY with the SPEC-H09 interpreter hint."
---

# SPEC-H10 — Closed Bronze Shell Check

> **Baseline:** SPEC-H09 merged (the Bronze check lives in `hkit-core/src/bronze.rs`). **Horizon:** V1. **Source:** split out of SPEC-H09 at the owner's request after four review rounds. **Reviews (Gemini, on the SPEC-H09 drafts that held this content):** r1 `ctx_67cdd9d8c1b7` FAIL 5 P0; r2 `ctx_313b4991268d` FAIL 4 P0; r3 `ctx_f026cb32f190` FAIL 5 P0 (threat model accepted); r4 `ctx_a6c8a600e809` FAIL 3 P0 / 3 P1 / 2 P2 (target `e3bf7e6`, report copied to `.storage/handoff/spec-h10-review-r4.md`): prefix redirects before the head (`>/tmp/cat rm -rf B/x`), `#` comments across newlines, `sed -n '-e1p;wdata/x'`, git write subcommands, `file`/`find` rules contradicting the 3.3 header. Apply r4 here before execution.

## 1. Principle

Invariant 1: Bronze is strictly read-only. SPEC-H08/H09 let agents read it by shell; this spec makes the write side sound for literal mentions.

**Threat model.** The hook stops a cooperative agent from writing to, or executing against, Bronze through a command that names a Bronze path literally. It is not a sandbox. Out of scope: paths built at run time (variables, `~`, `$HOME`, string concatenation), code in a script file, data flowing between pipeline segments (`find B | xargs rm`), and relative writes after `cd` into Bronze. A real guarantee would need OS-level read-only access, a separate decision.

## 2. Problem

The Bronze check is a deny list with holes. It returns early when no whole token is a protected path, and otherwise denies only listed forms. Probed with `hkit hook pre` at `main` @ `fd24509` or traced through the code (`B` = `/Users/shibuka/Projetos/alti`), all of these are ALLOWED:
- shell lexing: `cat /tmp/a & rm -rf B/x` (a single `&` is not a separator), `cat /tmp/a>B/x` (tokens split only on whitespace), `rm $'opencode.db'`;
- redirects: `cat B/a 1>B/x`, `2> B/x`, `&>B/x`, `0<>B/b`, `{fd}>B/x`, `cat /tmp/a >| B/cat` (the segmenter splits `>|` as a pipe), `git status > B/x` (git returns before the redirect check);
- attached paths: `cp /tmp/a --target-directory=B`, `dd of=B/x`, `sort -oB/x`, `tar -cfB/x.tar /tmp/a`;
- program text: `sed -n 'w B/x'`, `sed -n 'wdata/x' /tmp/a`, `awk '{print > "B/x"}'`, `awk '{print > "opencode.db"}' /tmp/a`;
- wrappers and shells: `env -S "rm B/a"`, `/usr/bin/env -S "rm opencode.db"`, `env -i bash -c "rm B/a"`, `nice sh -c "rm -rf data"`, `eval "rm B/a"`, `dash -c "rm B/a"`, `ksh -c "rm B/a"`;
- listed reads that write or execute: `find B -fprint B/x`, `sqlite3 -readonly B/db ".output B/x"`, `rg --pre B/evil x /tmp/f`, `rg --hostname-bin B/evil x /tmp/f`, `file -bC B/x`, `sort B/in -o B/out`.

## 3. Target Behavior

`check_protected_shell_mutation` becomes a closed procedure: detect a mention (3.1), deny writes and execution (3.2), then allow only the read list (3.3). It inspects the raw segment and the unstripped tokens it receives (`&tokens[cmd_idx..]`), not only `cmd_name`.

### 3.1 Mention
A **redirect operator** is, longest match first, `<<<`, `<<`, `>>`, `>|`, `>&`, `<>`, `>` or `<`, optionally preceded by digits `[0-9]+`. A segment names a protected path when any of these holds:
- **a token candidate** hits `path_hits_protected` after lexical `.`/`..` collapse (`data/../x` gives `x`). The candidates of a token are: the token; the text after a leading redirect operator; the text after its first `=`; and, for a single-dash token, every suffix after a leading run of letters (`-cfB/x` gives `cfB/x`, `fB/x`, `B/x`);
- **the raw segment** mentions it at a word boundary (`segment_mentions_protected`, the interpreter rule);
- the head is `sed` and a non-option token contains the protected path anywhere (`wdata/x`).

No mention: the check returns `None`. **Known false denials:** a command off the read list whose words include a relative protected name (in alti, `pytest -k data`, or `gh pr create --body "... data ..."`) is denied; pass long text through a file (`--body-file`). Heredoc bodies are split into one segment per line, so a heredoc line that mentions a protected path is denied too; write the text to a file first.

### 3.2 Deny
When the segment names a protected path, in order:
1. **Plain segment.** Lexing the raw segment with single quotes, double quotes and backslash escapes: outside single quotes there is no `$` or backtick; outside any quotes there is no `(`, `)`, `{`, `}`, and no `&` except inside a token of the form `[0-9]*>&[0-9]+` or `[0-9]*>&-` (so `2>&1` passes); and every unquoted `<` or `>` starts a token with a redirect operator. This denies `cat a & rm B`, `cat a>B/x`, `$(...)`, `$'...'`, `<(...)`, `>(...)`, `&>` and `{fd}>`.
2. **Redirect target.** An output redirect (any operator except `<`, `<<`, `<<<`) whose target, the rest of the token or the next token, hits a protected path.
3. **Bronze executable.** The head token (`tokens[0]`, unstripped, collapsed) contains `/` and hits a protected path. This also covers `>|`, which the segmenter splits so that the target becomes the next segment's head.
4. **git** returns `None` here and keeps its existing path through `check_git_segment` (it reaches this step only after 1-3).
5. **Interpreter or flag head:** an `INLINE_INTERPRETERS` head, or a head starting with `-` (a wrapper with flags, such as `env -S`), is denied with the SPEC-H09 interpreter hint.

### 3.3 Read list
Then the head must be on this list and its arguments must fit; anything else is denied with the hint: "Read it with a read-list command and pipe the output: `cat <path> | <cmd>`." Grammars follow GNU option rules: an option may appear anywhere before `--`; a single-letter value flag takes the rest of its cluster or the next token, and a value flag with nothing after it is denied; `-` alone is a positional; any flag outside the grammar is denied, including every `--long` option unless listed.
- **No condition:** `ls`, `cat`, `head`, `tail`, `grep`, `wc`, `stat`, `test`, `[`, `echo`, `printf`, and the SPEC-H09 additions `cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum`.
- **`file`:** no `--compile` and no `C` in any single-dash cluster.
- **`sort`:** clusters of `bcCdfghiMnrRsuVz`; value flags `-k`, `-t`.
- **`uniq`:** clusters of `cdiu`; value flags `-f`, `-s`; at most one positional, counting `-` and every token after `--`.
- **`sed`:** clusters of `nEr`; the first positional is the program and the rest are files; the program is `ADDRp`, `/RE/p` or `Nq`, where `N` and `M` are `[0-9]+`, `ADDR` is `N`, `$`, `N,M` or `N,$`, and `RE` has no `/`. This narrows the current rule (any program without `-i`).
- **`find`:** none of `-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint`, `-fprint0`, `-fprintf`, `-fls`.
- **`sqlite3`:** whole-token flags, not clusters: `-readonly` (required), `-header`, `-csv`, `-json`, `-line`, `-column`, `-list`, and `-separator X`; exactly two positionals, the database and one SQL string that does not start with `.` and contains none of `writefile`, `edit`, `load_extension`, `attach`, `vacuum`, `backup` as whole words in any case (word characters `[A-Za-z0-9_]`).

Not on the list: `awk` (several ways for a program to write; downstream `cut B | awk ...` still works), `rg` (`--pre` and `--hostname-bin` run programs; `grep -r` covers search; this narrows the current rule) and `xxd` (writes its second positional; `od` covers hex).

### 3.4 Interpreters
`INLINE_INTERPRETERS` gains `eval`, `exec`, `source`, `dash`, `ksh`, `fish`, `csh`, `tcsh`, `ash`, `mksh`.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/bronze.rs` (3.1, 3.2, 3.4), `crates/hkit-core/src/bronze_tests.rs` (every section 2 case denied) | AC-1, AC-3 | SPEC-H09 | `cargo test -p hkit-core` |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.3), `crates/hkit-core/src/bronze_tests.rs` | AC-2 | T01 | `cargo test -p hkit-core` |
| **T03** | Coordinator: `docs/tasks/SPEC-H10/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; run section 6 | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

## 5. Non-Goals

- Everything outside the threat model in section 1.
- No change to the segmenter (`split_shell_with`) or `find_command_head`: the plain-segment rule and the closed read list cover their gaps for Bronze.
- No OS-level sandbox in this spec.

## 6. Verification (T03)

With the rebuilt `hkit`, via `hkit hook pre` only: every section 2 case is HG-BRONZE-READONLY, and the SPEC-H09 section 6 alti commands keep their SPEC-H09 outcome.
