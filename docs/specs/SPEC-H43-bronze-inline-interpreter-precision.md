---
type: Spec
id: SPEC-H43
title: Bronze Gate Precision for Inline Interpreters and Inert Text
description: "Stop HG-BRONZE-READONLY from denying commands whose non-shell text (Python in python3 -c or heredocs, markdown in cat heredocs, regex operands, quoted notes) contains a root-ancestor-looking token such as a bare '/', without letting any SPEC-H40 negative or SPEC-H42 judge example through."
rag_index: false
tags: [spec, bronze, precision, hooks, shell-parsing]
related:
  - docs/specs/SPEC-H40-bronze-precision.md
  - docs/specs/SPEC-H42-bronze-os-layer.md
  - docs/specs/SPEC-H43-fixtures.md
  - docs/reports/2026-12-02-feature-ablation.md
created: 2026-12-02T00:00:00Z
updated: 2026-12-02T00:00:00Z
horizon: V2
adrs: []
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H43 — Bronze Gate Precision for Inline Interpreters and Inert Text

> **Baseline:** `main` @ `43dd35c` (SPEC-H42 T02). **Sequencing:** the SPEC-H42 T03/T04 sub-orchestrator is changing the same Bronze code now (`hook_bronze.rs`, `bronze_os.rs`, the AC-4 replay). Implementation of this spec starts **after H42 T03/T04 merge**, rebased onto that `main`, and must also pass H42 T04's replay list.

## 1. Context — evidence and root cause

The SPEC-H39 ablation (`docs/reports/2026-12-02-feature-ablation.md` §5) ran with hkit `49b80b6` and recorded **12 `HG-BRONZE-READONLY` denies in 8 of 80 runs, all false positives**. The same rule also blocked **3 read-only coordinator commands** and **1 Antigravity command**. All 16 are quoted verbatim in `docs/specs/SPEC-H43-fixtures.md` (F01–F16). Every full fixture (F01–F15) was replayed through the installed `hkit hook pre --host claude` and is still denied; no Bronze path is touched by any of them. `bronze_names.rs`, `bronze_lex.rs` and `shell_policy.rs` are unchanged between `49b80b6` and `43dd35c`.

**Root cause.** `check_protected_shell_mutation` (`crates/hkit-core/src/bronze.rs:539`) denies once `names_protected` (`bronze_names.rs:44`) says a segment names Bronze. `names_protected` judges **every token of every re-split segment as a shell path**, and three paths feed it text that is not shell:

1. **Inline interpreter scripts.** `nested_script_protected` (`bronze_names.rs:55`) re-splits the `-c`/`-e` argument of *every* `INLINE_INTERPRETERS` head (`bronze.rs:12`), including `python3`, `node`, `ruby`, `perl`, `uv`, as shell. This covers F05, F09, F10 and F11.
2. **Heredoc bodies.** `strip_inert_heredoc` (`shell_policy.rs:215`) drops a body only when the **whole command** is one heredoc into a sink (`cat`, `tee`, `gh pr|issue`, `git commit`). Otherwise each body line becomes a shell segment:
   - Python fed to `python3 -` or `uv run python -`: F01–F04, F06–F08, F12, F16.
   - Markdown in two `cat > f <<'EOF'` blocks followed by other commands: F13.
3. **Root-ancestor matching.** On those segments, `names_ancestor` (`bronze.rs:106`) treats `/` (Python division or `pathlib` join: `p / n`, `root / "harness"`) as an ancestor of every absolute protected root (`/Users/shibuka/Projetos/alti`). Three variants of the same mistake:
   - **F14:** a mid-word suffix `x/.` of a quoted note collapses to `/` in the suffix branch (`bronze_names.rs:~200`), which only excludes the literal `"/"`.
   - **F13 line 12:** a backtick pair `` `a`/`b` `` leaves a bare `/`.
   - **F15:** a regex operand `'FAILED [^ ]*'` inside `$(grep …)`. Hypothesis, to be confirmed by the T01 RED: an empty-literal-prefix glob is resolved against `$HOME` in `glob_names_root` (`bronze.rs:115`).

Minimal reproductions (installed binary, 2026-12-02):

| command | today |
|---|---|
| `python3 -c "print(6 / 3)"` | deny |
| `python3 -c "print(6 * 3)"` | allow |
| `python3 - <<'PY'` / `x = 6 / 3` / `PY` | deny (`'x' outside the Bronze read list`) |
| same with `6 * 3` | allow |
| `orca x --note "x/."` | deny; `--note "x/"` allows |
| `echo "$(grep -o 'FAILED [^ ]*' f)"` | deny; `echo "$(head -2 f)"` allows |

## 2. Design Gate (deepest-module plan)

1. **Target:** `crates/hkit-core/src/bronze_names.rs` (`names_protected_depth`, `nested_script_protected`, suffix branch) and `crates/hkit-core/src/shell_policy.rs` (`strip_inert_heredoc`). Add one new pure helper module `crates/hkit-core/src/bronze_script.rs` (`<= 250L`), described in the next item. No change to `bronze_git.rs`, `hook_bronze.rs` or `bronze_os.rs`.
2. **The helper:** `script_names_protected(lang, script, protected) -> bool` for **non-shell** interpreters. It scans quoted string literals (`'…'`, `"…"`, triple quotes, backtick template strings) and returns true when:
   - (a) the raw script mentions a protected entry or one of its home spellings (`segment_mentions_protected`, unchanged), or
   - (b) a string literal's content is itself a protected path or a root ancestor (`path_hits_protected` or `names_ancestor` on the literal: `'/'`, `"~"`, `'~/.claude'`, `"/Users/shibuka"`).
   
   Operators and identifiers outside literals are never path candidates. Shell interpreters (`bash`, `sh`, `zsh`, `dash`, `ksh`, `fish`, `eval`, `source`, `exec`, …) keep today's recursive shell re-split.
3. **Heredocs:** in a command with heredocs, take each body's language from the head that consumes it:
   - **sink** (`cat`, `tee`, …): the body is inert. This now holds for every heredoc in the command, not only a single-heredoc command.
   - **non-shell interpreter:** the body goes to `script_names_protected`.
   - **shell or unknown head:** today's shell re-split (fail-closed).
4. **Mid-word suffixes:** in the suffix branch, a suffix that starts mid-word (the preceding char is not a delimiter: space, quote, `=`, `(`, `` ` ``, `$(`) and collapses to `/` is not an ancestor mention. Whole tokens (`/`, `/.`, `//`) keep today's behavior.
5. **Glob operands:** a relative glob with an empty literal prefix (`*`, `[^ ]*`) is not resolved against `$HOME` unless it starts with a home spelling. If the T01 RED shows a frozen H40 negative depends on today's behavior, restrict the change instead to the pattern operand of read-list heads (`grep`, `rg`, `sed` script), and record which.
6. **Line caps:** `bronze.rs` (660), `bronze_names.rs` (512) and `shell_policy.rs` stay `<= 750L` formatted; the new helper takes the logic rather than growing them.
7. **Fail-closed:** an unrecognized interpreter, an unparseable heredoc, or a script whose literals cannot be scanned (unbalanced quotes) falls back to today's path.

## 3. Acceptance Criteria

- **AC-1 (False positives allowed; frozen, RED first).** New `crates/hkit-core/tests/bronze_inline.rs` (`tests_frozen`), committed as `test(SPEC-H43 T01): RED`. It asserts that `evaluate_pre` **allows**:
  - fixtures F01–F15 verbatim from `SPEC-H43-fixtures.md`, with the `/private/var/folders/...` clone paths kept as is;
  - the §1 minimal allows;
  - `python3 -c "print(6 / 3)"`, the `x = 6 / 3` heredoc, `root / 'harness'` in a `uv run python -` heredoc, `orca x --note "x/."`, `` echo "`a`/`b`" ``, and `echo "$(grep -o 'FAILED [^ ]*' f)"`.
  
  F16 is a truncated preview and is not a test case. On `43dd35c` every case in this file is denied (the RED).
- **AC-2 (Nothing real gets through).** Same frozen file, every case below **denies**:
  - **Must-deny probes (all deny today):**
    - `python3 -c "open('/Users/shibuka/Projetos/alti/x.txt','w').write('x')"`
    - the same write in a `python3 - <<'PY'` heredoc
    - `python3 -c "import shutil; shutil.rmtree('/Users/shibuka/.claude/projects')"`
    - `python3 - <<'PY'` / `import os` / `os.remove(os.path.expanduser('~/.claude/projects/a.jsonl'))` / `PY`
    - `uv run python /Users/shibuka/.gemini/antigravity-cli/brain/x/scratch/inspect.py` (the Antigravity true positive at 16:11:21 UTC)
    - `bash -c "rm -rf /"`
    - `cat /Users/shibuka/.claude/projects/p/s.jsonl | python3 x.py`
  - **New must-deny (the literal rule):** `python3 -c "import shutil; shutil.rmtree('/')"` and `node -e "require('fs').rmSync('~', {recursive: true})"`.
  - **Shell heredocs stay shell:** `bash <<'SH'` / `rm -rf ~/.claude/projects` / `SH`.
  - **Sink with a live line:** a sink heredoc followed by `; rm -rf <bronze>`.
  
  Every existing frozen Bronze suite keeps its result **unchanged and unedited**: `crates/hkit-core/tests/bronze_{negative,parser,home,expand,ancestor,judge,compound,check3,hardening}.rs`, `crates/hkit-cli/tests/bronze_host{,_negative}.rs` (64 tests), `bronze_tests.rs`, and the H42 tests in `hook_bronze.rs`/`bronze_git.rs`. So does the SPEC-H42 AC-4 replay list (H40 frozen negatives plus the four judge rounds' examples) once H42 T04 merges.
- **AC-3 (Language-aware scripts and inert heredocs).** Implement §2.2–2.5 so AC-1 passes and AC-2 stays green. `HookDecision` rule and remediation text are unchanged for true denies.
- **AC-4 (Precision replay + docs).** An offline replay script under `harness/` (no model) re-runs every Bash `tool_input.command` from the 80 ablation runs' `stdout.jsonl` through `hkit hook pre`, before and after.
  - It reports Bronze denies: **12 before, 0 after**, with no new deny.
  - The SPEC-H40 §6 log and this spec's log record the result.
  - `AGENTS.md` is unchanged.

## 4. Non-Goals

- No change to `protected_paths`, the `safety` group's non-toggleability, the deny hint texts, the git clone/push rules (H42 T02), or the OS layer (`bronze_os.rs`, Seatbelt).
- No full Python, JavaScript or Ruby parser. A string-literal scanner is enough, and anything it cannot scan fails closed (§2.7).
- No exception keyed on host, path or session (e.g. "temp clones are safe"): decisions stay purely lexical.
- No fix for the `cd /tmp/c && git push` gap documented in `hook_bronze.rs:3-4`.
- No runtime toggle or env var for this behavior.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-2 (RED) | `crates/hkit-core/tests/bronze_inline.rs` (frozen) | SPEC-H42 T03/T04 merged |
| T02 | AC-3 | new `crates/hkit-core/src/bronze_script.rs`, `crates/hkit-core/src/bronze_names.rs`, `crates/hkit-core/src/lib.rs` (mod line) | T01 |
| T03 | AC-3 | `crates/hkit-core/src/shell_policy.rs` (`strip_inert_heredoc` → per-heredoc inertness and language), `crates/hkit-core/src/bronze.rs` (glob operand, §2.5) | T02 |
| T04 | AC-4 | `harness/bronze_replay.py` (`<= 200L`) + test, `docs/specs/SPEC-H40-bronze-precision.md` §6, this spec §6 | T03 |

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`. Every frozen Bronze suite is unchanged since its RED commit, `bronze_inline.rs` is unchanged since `test(SPEC-H43 T01): RED`, and the H42 T04 replay is green. `hkit verify --diff --repo .` PASS. The AC-4 replay reports 12 → 0.

## 7. Log

- 2026-12-02: drafted from the SPEC-H39 T05 ablation evidence. Fixtures replayed on installed `49b80b6`; root cause bisected to non-shell text reaching `names_protected` (§1).
