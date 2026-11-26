---
type: Spec
id: SPEC-H09
title: Bronze Reads by Shell and Staged Verify-then-Commit
description: Follow-up from the SPEC-H08 dogfood on alti. The Bronze shell check becomes a closed procedure (detect any literal mention, require a plain segment, deny writes and execution, allow only a read list with flag grammars), inline interpreters stay denied with a better hint, and the verify-then-commit form accepts a leading git add. shell_policy.rs is split first.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, commit-gate, dogfood, alti]
related:
  - docs/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-cli/src/hook_state.rs
updated: 2026-11-26T23:00:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
acs:
  AC-1: "A segment that names a protected path (section 3.1) is HG-BRONZE-READONLY when it breaks the plain-segment rule, redirects output to a protected path, or runs an executable under a protected path; every case in section 2.4 is denied, and git segments get the same three checks before their existing path."
  AC-2: "A segment that names a protected path is allowed only when its head is on the read list (section 3.3) and its arguments fit that command's grammar, with options recognized anywhere before --; every other head, including awk, rg, tar, cp, dd and wrappers such as env, nice or timeout, is HG-BRONZE-READONLY with a hint to read with cat and pipe; each pipeline segment is judged on its own."
  AC-3: "A segment whose head is an interpreter (INLINE_INTERPRETERS, which now also lists eval, exec, source, dash, ksh, fish, csh, tcsh, ash, mksh) or a flag and that names a protected path is HG-BRONZE-READONLY, and the hint names the Read tool, piping a read-list command into the interpreter, and a script file outside the protected path."
  AC-4: "is_verify_then_commit accepts exactly [hkit verify, git commit] or [git add, hkit verify, git commit] joined by &&; the git add segment is bare git with at least one argument from -A, --all, -u, --update, -- and paths (every token after -- is a path, and -- needs at least one); -f, --force, clusters and any other flag are rejected."
  AC-5: "The SPEC-H08 allowlists move to a new core module allowlist.rs and the Bronze shell check moves to a new core module bronze.rs (pure moves, re-exported from shell_policy so callers do not change), and every touched file stays within 750 lines."
---

# SPEC-H09 — Bronze Reads by Shell and Staged Verify-then-Commit

> **Baseline:** `main` @ `fd24509` (SPEC-H08 merged). **Horizon:** V1. **Source:** SPEC-H08 dogfood on alti (worktree `dogfood-h06-audit`, task SPEC-003/T02, commits `493e240`, `233ef7e`). In that task's 85 hook events there were 4 denials, and two kinds of them blocked analysis instead of delivery. **Reviews (Gemini):** r1 `ctx_67cdd9d8c1b7` FAIL 5 P0; r2 `ctx_313b4991268d` FAIL 4 P0; r3 `ctx_f026cb32f190` FAIL 5 P0. r3 made the check closed; r4 closes the shell-lexing gaps r3 found with one plain-segment rule instead of more cases.

## 1. Principle

Same as SPEC-H08 section 1: hooks gate deliverables, not thinking. Reading a protected source is thinking; writing to it is not allowed.

**Threat model.** The hook stops a cooperative agent from writing to, or executing against, Bronze through a command that names a Bronze path literally. It is not a sandbox. Out of scope: paths built at run time (variables, `~`, `$HOME`, string concatenation), code in a script file, data flowing between pipeline segments (`find B | xargs rm`), and relative writes after `cd` into Bronze. A real guarantee would need OS-level read-only access, a separate decision. r3 judged this boundary reasonable.

## 2. Problem

1. **Bronze reads by shell are denied.** alti protects `data/`. To understand the data, the worker ran `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk ...` and got HG-BRONZE-READONLY. `check_protected_shell_mutation` (`hkit-core/src/shell_policy.rs:456-524`) allows only `ls`, `cat`, `head`, `tail`, `grep`, `rg`, `wc`, `stat`, `file`, `test`, `[`, `sed` without `-i`, `find` without `-delete`/`-exec`/`-execdir`, and `sqlite3 -readonly`. Two `python3 -c` reads were denied too, as intended, but the hint did not say how to read instead.
2. **The staged commit form is denied.** `git add tests/... && hkit verify --diff && git commit -m ...` got HG-COMMIT-STALE-TREE: SPEC-H08 accepts only the exact two-segment form.
3. **`shell_policy.rs` is at 739/750 lines**, so any policy change needs a split first.
4. **The Bronze check is a deny list with holes.** It returns early when no whole token is a protected path (`:477-486`), and otherwise denies only listed forms. Probed with the installed `hkit hook pre` or traced through the code (`B` = `/Users/shibuka/Projetos/alti`), all of these are ALLOWED today:
   - shell lexing: `cat /tmp/a & rm -rf B/x` (a single `&` is not a separator, `:109-125`), `cat /tmp/a>B/x` (tokens split only on whitespace), `rm $'opencode.db'`;
   - redirects: `cat B/a 1>B/x`, `2> B/x`, `&>B/x`, `0<>B/b`, `{fd}>B/x`, `cat /tmp/a >| B/cat` (the segmenter splits `>|` as a pipe), `git status > B/x` (git returns before the redirect check, `:487-489`);
   - attached paths: `cp /tmp/a --target-directory=B`, `dd of=B/x`, `sort -oB/x`, `tar -cfB/x.tar /tmp/a`;
   - program text: `sed -n 'w B/x'`, `sed -n 'wdata/x' /tmp/a`, `awk '{print > "B/x"}'`, `awk '{print > "opencode.db"}' /tmp/a`;
   - wrappers and shells: `env -S "rm B/a"`, `/usr/bin/env -S "rm opencode.db"`, `env -i bash -c "rm B/a"`, `nice sh -c "rm -rf data"`, `eval "rm B/a"`, `dash -c "rm B/a"`, `ksh -c "rm B/a"`;
   - listed reads that write or execute: `find B -fprint B/x`, `sqlite3 -readonly B/db ".output B/x"`, `rg --pre B/evil x /tmp/f`, `rg --hostname-bin B/evil x /tmp/f`, `file -bC B/x`, `sort B/in -o B/out` (options after a positional).

## 3. Target Behavior

`check_protected_shell_mutation` becomes a closed procedure: detect a mention (3.1), deny writes and execution (3.2), then allow only the read list (3.3). It inspects the raw segment and the unstripped tokens it receives (`&tokens[cmd_idx..]`), not only `cmd_name`.

### 3.1 Mention
A **redirect operator** is, longest match first, `<<<`, `<<`, `>>`, `>|`, `>&`, `<>`, `>` or `<`, optionally preceded by digits `[0-9]+`. A segment names a protected path when any of these holds:
- **a token candidate** hits `path_hits_protected` after lexical `.`/`..` collapse (`data/../x` gives `x`). The candidates of a token are: the token; the text after a leading redirect operator; the text after its first `=`; and, for a single-dash token, every suffix after a leading run of letters (`-cfB/x` gives `cfB/x`, `fB/x`, `B/x`);
- **the raw segment** mentions it at a word boundary (`segment_mentions_protected`, today's interpreter rule);
- the head is `sed` and a non-option token contains the protected path anywhere (`wdata/x`).

No mention: the check returns `None`, as today. **Known false denials:** a command off the read list whose words include a relative protected name (in alti, `pytest -k data`, or `gh pr create --body "... data ..."`) is denied; pass long text through a file (`--body-file`). Heredoc bodies are split into one segment per line today, so a heredoc line that mentions a protected path is denied too (seen twice while writing this spec); write the text to a file first. `echo` and `printf` are on the read list so plain messages pass.

### 3.2 Deny
When the segment names a protected path, in order:
1. **Plain segment.** Lexing the raw segment with single quotes, double quotes and backslash escapes: outside single quotes there is no `$` or backtick; outside any quotes there is no `(`, `)`, `{`, `}`, and no `&` except inside a token of the form `[0-9]*>&[0-9]+` or `[0-9]*>&-` (so `2>&1` passes); and every unquoted `<` or `>` starts a token with a redirect operator. This denies `cat a & rm B`, `cat a>B/x`, `$(...)`, `$'...'`, `<(...)`, `>(...)`, `&>` and `{fd}>`.
2. **Redirect target.** An output redirect (any operator except `<`, `<<`, `<<<`) whose target, the rest of the token or the next token, hits a protected path.
3. **Bronze executable.** The head token (`tokens[0]`, unstripped, collapsed) contains `/` and hits a protected path. This also covers `>|`, which the segmenter splits so that the target becomes the next segment's head.
4. **git** returns `None` here and keeps its existing path through `check_git_segment` (it reaches this step only after 1-3).
5. **Interpreter or flag head:** an `INLINE_INTERPRETERS` head, or a head starting with `-` (a wrapper with flags, such as `env -S`), is denied with the hint in 3.4.

### 3.3 Read list
Then the head must be on this list and its arguments must fit; anything else is denied with the hint: "Read it with a read-list command and pipe the output: `cat <path> | <cmd>`." Grammars follow GNU option rules: an option may appear anywhere before `--` (so `sort B/in -o B/out` is caught); a single-letter value flag takes the rest of its cluster or the next token, and a value flag with nothing after it is denied; `-` alone is a positional; any flag outside the grammar is denied, including every `--long` option unless listed.
- **No condition:** `ls`, `cat`, `head`, `tail`, `grep`, `wc`, `stat`, `test`, `[`, `echo`, `printf`, `cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum` (r1 checked the new ones on macOS and GNU).
- **`file`:** no `--compile` and no `C` in any single-dash cluster.
- **`sort`:** clusters of `bcCdfghiMnrRsuVz`; value flags `-k`, `-t`.
- **`uniq`:** clusters of `cdiu`; value flags `-f`, `-s`; at most one positional, counting `-` and every token after `--`.
- **`sed`:** clusters of `nEr`; the first positional is the program and the rest are files; the program is `ADDRp`, `/RE/p` or `Nq`, where `N` and `M` are `[0-9]+`, `ADDR` is `N`, `$`, `N,M` or `N,$`, and `RE` has no `/`. This narrows today's rule (any program without `-i`), since `w`, `W` and GNU `e` can write or execute.
- **`find`:** none of `-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint`, `-fprint0`, `-fprintf`, `-fls`.
- **`sqlite3`:** whole-token flags, not clusters: `-readonly` (required), `-header`, `-csv`, `-json`, `-line`, `-column`, `-list`, and `-separator X`; exactly two positionals, the database and one SQL string that does not start with `.` and contains none of `writefile`, `edit`, `load_extension`, `attach`, `vacuum`, `backup` as whole words in any case (word characters `[A-Za-z0-9_]`, so `1-writefile(` matches).

Not on the list: `awk` (r1 and r2 found five ways for an awk program to write; downstream `cut B | awk ...` still works because that awk segment does not name Bronze), `rg` (`--pre` and `--hostname-bin` run programs; `grep -r` covers search; this narrows today's rule) and `xxd` (writes its second positional; `od` covers hex).

### 3.4 Inline interpreters
`INLINE_INTERPRETERS` gains `eval`, `exec`, `source`, `dash`, `ksh`, `fish`, `csh`, `tcsh`, `ash`, `mksh`. The hint becomes: "Read the file with the Read tool, or pipe a read-list command into the interpreter (`cat <path> | python3 -c ...`), or put the code in a script outside the protected path."

### 3.5 Staged verify-then-commit
`is_verify_then_commit` accepts exactly `[hkit verify, git commit]` or `[git add, hkit verify, git commit]` joined by `&&`, with no other operator; `[git add, git commit]` is rejected. The `git add` segment is bare `git add` with at least one argument, each one of `-A`, `--all`, `-u`, `--update`, `--` or a path not starting with `-`; every token after `--` is a path, and `--` needs at least one. Clusters, `-f`, `--force` and every other flag are rejected. Other SPEC-H08 rules are unchanged. r1-r3 confirmed this opens no bypass: without `-f` git refuses ignored paths (`.storage/`), the Bronze check runs on each segment before `pre_receipt_gate` (`hook.rs:353-375`), and the tree hash (`hook_state.rs:264-290`) covers staged changes.

### 3.6 Split
- `recovery_allowed`, `is_agent_memory_path`, `is_verify_then_commit` and their helpers move to `hkit-core/src/allowlist.rs`.
- `INLINE_INTERPRETERS`, `collect_protected_paths`, `path_hits_protected`, `check_protected_shell_mutation` and the private `segment_mentions_protected` move to `hkit-core/src/bronze.rs`.
- `shell_policy.rs` re-exports the public and crate-visible items that callers use (`pub use` / `pub(crate) use`), so `hooks.rs`, `hook.rs` and `hook_state.rs` compile unchanged. `shell_policy_tests.rs` stays in place and keeps testing through `crate::shell_policy::`.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs`, `crates/hkit-core/src/allowlist.rs` (new), `crates/hkit-core/src/bronze.rs` (new), `crates/hkit-core/src/shell_policy_tests.rs` (one test through the re-exports, `// SPEC-H09:AC-5`), `crates/hkit-core/src/lib.rs` (`pub mod allowlist; pub mod bronze;`) | AC-5 | — | `cargo test --workspace` with the same test count plus one; `wc -l` of every touched file <= 750 |
| **T02** | `crates/hkit-core/src/bronze.rs` (3.1, 3.2, 3.4), `crates/hkit-core/src/bronze_tests.rs` (new, `#[path]`; every section 2.4 case denied) | AC-1, AC-3 | T01 | `cargo test -p hkit-core` |
| **T03** | `crates/hkit-core/src/bronze.rs` (3.3), `crates/hkit-core/src/bronze_tests.rs` | AC-2 | T02 | `cargo test -p hkit-core` |
| **T04** | `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/shell_policy_tests.rs`, `crates/hkit-cli/src/hook_state_tests.rs` (one end-to-end case through `pre_receipt_gate`) | AC-4 | T01 | `cargo test --workspace` |
| **T05** | Coordinator: `docs/tasks/SPEC-H09/*`, this spec (`status: active`, log), `docs/INDEX.md`, `CLAUDE.md` (module map: `allowlist`, `bronze`); rebuild and reinstall `hkit`; run section 6 | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T02 then T03 run in sequence (same files); T04 runs in parallel with them (no shared file). Every AC is cited by a test in a `*_tests.rs` file.

## 5. Non-Goals

- Everything outside the threat model in section 1.
- No interpreter exception: `python -c` on Bronze stays denied.
- No change to the segmenter (`split_shell_with`) or `find_command_head`: the plain-segment rule and the closed read list cover their gaps for Bronze.
- No new commit forms beyond the leading `git add`.
- No change to transcripts or the memory carve-out.

## 6. Verification (T05)

With the rebuilt `hkit`, via `hkit hook pre` only (no real writes or commits):
- Against the alti dogfood worktree, the commands denied in SPEC-003/T02:
  - `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c`: allowed.
  - `python3 -c "open('data/billing/invoices.csv').read()"`: still denied, with the new hint.
  - `git add tests/integration/test_altpay_rules.py && hkit verify --diff && git commit -m x`: passes the pre-hook.
- Every section 2.4 case: HG-BRONZE-READONLY.
