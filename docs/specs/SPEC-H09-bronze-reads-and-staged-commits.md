---
type: Spec
id: SPEC-H09
title: Bronze Reads by Shell and Staged Verify-then-Commit
description: Follow-up from the SPEC-H08 dogfood on alti. Bronze write detection closes its known holes, common read-only shell utilities may read protected Bronze paths under closed flag grammars, inline interpreters stay denied with a better hint, and the verify-then-commit form accepts a leading git add. shell_policy.rs is split first.
rag_index: false
tags: [spec, hooks, bronze, shell-policy, commit-gate, dogfood, alti]
related:
  - docs/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md
  - crates/hkit-core/src/shell_policy.rs
  - crates/hkit-cli/src/hook_state.rs
updated: 2026-11-26T21:00:00Z
horizon: V1
adrs: [ADR-H04]
status: draft
acs:
  AC-1: "Every Bronze write form in section 3.1 is HG-BRONZE-READONLY: fd-prefixed and & redirections, <> redirections, process or command substitution in a segment that names a protected path, protected paths attached to an option (--opt=PATH, of=PATH, -oPATH), awk or sed program text naming a protected path, sed -i/-f clusters, and find write or exec actions."
  AC-2: "A shell segment whose command is on the Bronze read list (section 3.2) may name a protected path; sort, uniq and awk pass only within their closed flag grammars, and anything outside a grammar is HG-BRONZE-READONLY; each pipeline segment is judged on its own."
  AC-3: "An inline interpreter (python -c, bash -c, uv run python -c, ...) that references a protected path is still HG-BRONZE-READONLY, and the hint names the Read tool, the shell read list and a script file outside the protected path."
  AC-4: "is_verify_then_commit accepts exactly [hkit verify, git commit] or [git add, hkit verify, git commit] joined by &&; the git add segment is bare git with at least one argument from -A, --all, -u, --update, -- and paths (every token after -- is a path); -f, --force, clusters and any other flag are rejected."
  AC-5: "The SPEC-H08 allowlists move to a new core module allowlist.rs and the Bronze shell check moves to a new core module bronze.rs (pure moves, re-exported from shell_policy so callers do not change), and every touched file stays within 750 lines."
---

# SPEC-H09 — Bronze Reads by Shell and Staged Verify-then-Commit

> **Baseline:** `main` @ `fd24509` (SPEC-H08 merged). **Horizon:** V1. **Source:** SPEC-H08 dogfood on alti (worktree `dogfood-h06-audit`, task SPEC-003/T02, commits `493e240`, `233ef7e`). In that task's 85 hook events there were 4 denials, and two kinds of them blocked analysis instead of delivery. **Review r1** (Gemini, `ctx_67cdd9d8c1b7`): FAIL, 5 P0 / 4 P1 / 2 P2; coordinator probes of the installed `hkit` found more write holes, listed in section 2.4.

## 1. Principle

Same as SPEC-H08 section 1: hooks gate deliverables, not thinking. Reading a protected source is thinking; writing to it is not allowed. Read access only widens after write detection is sound.

## 2. Problem

1. **Bronze reads by shell are denied.** alti protects `data/`. To understand the data, the worker ran `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk ...` and got HG-BRONZE-READONLY. `check_protected_shell_mutation` (`hkit-core/src/shell_policy.rs:456-524`) allows `ls`, `cat`, `head`, `tail`, `grep`, `rg`, `wc`, `stat`, `file`, `test`, `[`, `sed` without `-i`, `find` without `-delete`/`-exec`/`-execdir`, and read-only `sqlite3`. It denies everything else, including `cut`, `awk`, `sort` and `uniq`. Two `python3 -c` / `uv run python -c` reads were denied too. That is intended, since an interpreter can write, but the hint did not say how to read instead.
2. **The staged commit form is denied.** The worker ran `git add tests/... && hkit verify --diff && git commit -m ...` and got HG-COMMIT-STALE-TREE: SPEC-H08 accepts only the exact two-segment form.
3. **`shell_policy.rs` is at 739/750 lines**, so any policy change needs a split first.
4. **Bronze write detection has holes today.** Probed with the installed `hkit hook pre` (`B` = `/Users/shibuka/Projetos/alti`), all of these are ALLOWED:
   - `cat B/a 1>B/x`, `cat B/a 2> B/x`, `cat B/a &>B/x`, `cat B/a 0<>B/b`: the redirect check (`shell_policy.rs:490-494`) only sees tokens equal to or starting with `>`.
   - `cp /tmp/a --target-directory=B`, `dd if=/tmp/a of=B/x`, `sort -oB/x /tmp/a`: a path glued to an option is never a candidate, so `touches_protected` is false and the check returns early (`:477-486`).
   - `sed -n 'w B/x' /tmp/a`, `awk '{print > "B/x"}' /tmp/a`: the path sits inside program text after a quote.
   - `find B -fprint B/x`: only `-delete`/`-exec`/`-execdir` are checked.

## 3. Target Behavior

### 3.1 Bronze write detection (first)
In `check_protected_shell_mutation`:
- **Candidates.** A token names a protected path when any of these hits it: the token with quotes trimmed; the text after a leading redirect operator; the text after the first `=`; for a single-dash token longer than two characters, the text after its first two characters (`-oPATH`).
- **Redirects.** An output redirect is a token equal to, or starting with, `[0-9]*>`, `[0-9]*>>`, `[0-9]*>&`, `[0-9]*<>`, `&>` or `&>>`. Its target is the rest of the token or the next token. A target that hits a protected path is denied for every command.
- **Substitution.** A segment that names a protected path and contains `>(`, `<(`, `$(` or a backtick is denied.
- **Program text.** For `awk` and `sed`, the raw segment is scanned with `segment_mentions_protected`, as for interpreters. A program text (first non-option argument, or each `-e` value) that names a protected path is denied, so `w B/x`, `print > "B/x"` and `system("rm B/x")` are caught.
- **sed:** denied with `--in-place*`, `--file*`, or a single-dash cluster containing `i` or `f` (`-i`, `-ni`, `-i.bak`, `-f prog`).
- **find:** denied with `-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint`, `-fprint0`, `-fprintf` or `-fls`.

### 3.2 Bronze read list
In addition to the existing read-only commands, these pass on protected paths with no condition: `cut`, `tr`, `paste`, `nl`, `od`, `column`, `comm`, `cmp`, `diff`, `jq`, `md5`, `md5sum`, `shasum`, `sha256sum` (r1 verified none writes or executes on macOS or GNU). These pass only inside a closed grammar parsed with getopt rules (a value flag takes the rest of its cluster or the next token, `--` ends options); any other flag, including every `--long` option, is denied:
- `sort`: clusters of `bcCdfghiMnrRsuVz`; value flags `-k`, `-t`. So `-o`, `-T`, `-S`, `--output`, `--compress-program` and `--temporary-directory` are all outside the grammar.
- `uniq`: clusters of `cdiu`; value flags `-f`, `-s`; at most one positional, counting `-` and every token after `--`.
- `awk`: value flags `-F`, `-v` only (so `-f`, `-i`, `-l`, `-E` and long options are denied). The program text must not contain the word `system`, a `|` that is not part of `||`, or a `>` that follows `print` or `printf` within the same statement (text between `{`, `}`, `;` or newline). So `$4 > 100 { print $1 }` and `$1=="a" || $1=="b"` pass, `{ print $1 > "out" }` and `"cmd" | getline` do not.

`xxd` is not added: it writes its second positional even without `-r`, and `od` covers hex reads.

### 3.3 Inline interpreters
They stay denied when they reference a protected path. The hint becomes: "Read the file with the Read tool, use a read-list command (cat, head, cut, awk, sort, uniq, jq ...), or put the reading code in a script outside the protected path and run that script."

### 3.4 Staged verify-then-commit
`is_verify_then_commit` accepts exactly two segments `[hkit verify, git commit]` or three segments `[git add, hkit verify, git commit]` joined by `&&`, with no other operator; `[git add, git commit]` is rejected. The `git add` segment is bare `git add` with at least one argument, each one of `-A`, `--all`, `-u`, `--update`, `--` or a path not starting with `-`; every token after `--` is a path. Clusters (`-fA`, `-Au`), `-f`, `--force` and every other flag are rejected. Every other SPEC-H08 rule (bare names, flag limits, no env prefix) is unchanged. r1 checked that this opens no bypass: without `-f` git refuses ignored paths (`.storage/`), the Bronze check still runs on each segment, and the tree hash (`hook_state.rs:264-290`) covers staged changes.

### 3.5 Split
- `recovery_allowed`, `is_agent_memory_path`, `is_verify_then_commit` and their private helpers move to `hkit-core/src/allowlist.rs`; `shell_policy_tests.rs` is renamed to `allowlist_tests.rs`.
- `INLINE_INTERPRETERS`, `collect_protected_paths`, `path_hits_protected`, `segment_mentions_protected` and `check_protected_shell_mutation` move to `hkit-core/src/bronze.rs`.
- `shell_policy.rs` re-exports both (`pub use` / `pub(crate) use`), so `hooks.rs`, `hook.rs` and `hook_state.rs` compile unchanged.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/shell_policy.rs`, `crates/hkit-core/src/allowlist.rs` (new), `crates/hkit-core/src/bronze.rs` (new), `crates/hkit-core/src/allowlist_tests.rs` (renamed from `shell_policy_tests.rs`, plus one test calling the functions through `crate::shell_policy::` re-exports, cited `// SPEC-H09:AC-5`), `crates/hkit-core/src/lib.rs` (`pub mod allowlist; pub mod bronze;`) | AC-5 | — | `cargo test --workspace` with the same test count plus one; `wc -l` of every touched file <= 750 |
| **T02** | `crates/hkit-core/src/bronze.rs` (section 3.1), `crates/hkit-core/src/bronze_tests.rs` (new, `#[path]`; every case from section 2.4 denied) | AC-1 | T01 | `cargo test -p hkit-core` |
| **T03** | `crates/hkit-core/src/bronze.rs` (sections 3.2, 3.3), `crates/hkit-core/src/bronze_tests.rs` | AC-2, AC-3 | T02 | `cargo test -p hkit-core` |
| **T04** | `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/allowlist_tests.rs`, `crates/hkit-cli/src/hook_state_tests.rs` (one end-to-end case through `pre_receipt_gate`) | AC-4 | T01 | `cargo test --workspace` |
| **T05** | Coordinator: `docs/tasks/SPEC-H09/*`, this spec (`status: active`, log), `docs/INDEX.md`, `CLAUDE.md` (module map: `allowlist`, `bronze`); rebuild and reinstall `hkit`; run section 6 | — | all | `hkit verify --layer contract`, `mise run test-all`, section 6 |

T02 then T03 run in sequence (same files); T04 runs in parallel with them. Every AC is cited by a test in a `*_tests.rs` file.

## 5. Non-Goals

- No interpreter exception: `python -c` on Bronze stays denied.
- No new commit forms beyond the leading `git add`.
- No cwd tracking: a write by relative path after `cd` into a Bronze tree in an earlier segment is out of scope.
- No change to transcripts or the memory carve-out.

## 6. Verification (T05)

With the rebuilt `hkit`, via `hkit hook pre` only (no real writes or commits):
- Against the alti dogfood worktree, the commands denied in SPEC-003/T02:
  - `head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c`: allowed.
  - `python3 -c "open('data/billing/invoices.csv').read()"`: still denied, with the new hint.
  - `git add tests/integration/test_altpay_rules.py && hkit verify --diff && git commit -m x`: passes the pre-hook.
- Every section 2.4 case: HG-BRONZE-READONLY.
