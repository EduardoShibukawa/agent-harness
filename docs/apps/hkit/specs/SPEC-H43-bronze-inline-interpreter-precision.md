---
type: Spec
id: SPEC-H43
title: Bronze Gate Precision for Inline Interpreters and Inert Text
description: "Stop HG-BRONZE-READONLY from denying commands whose non-shell text (Python in python3 -c or heredocs, markdown in cat heredocs, quoted notes, grep patterns) contains a root-ancestor-looking token such as a bare '/', without letting any SPEC-H40 negative, SPEC-H42 judge example or newly named bypass through."
rag_index: false
tags: [spec, bronze, precision, hooks, shell-parsing]
related:
  - docs/specs/SPEC-H40-bronze-precision.md
  - docs/specs/SPEC-H42-bronze-os-layer.md
  - docs/specs/SPEC-H43-fixtures.md
created: 2026-12-02T00:00:00Z
updated: 2026-12-07T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4, AC-5]
---

# SPEC-H43 — Bronze Gate Precision for Inline Interpreters and Inert Text

> **Baseline:** `main` @ `43dd35c` (SPEC-H42 T02). **Sequencing:** the SPEC-H42 T03/T04 sub-orchestrator is changing the same Bronze code now (`hook_bronze.rs`, `bronze_os.rs`, the AC-4 replay). Implementation starts **after H42 T03/T04 merge**, on that `main`, and must also pass H42 T04's replay list. **Safety rule:** where a precision fix conflicts with a deny, the deny wins and the fixture moves to §4 residuals. Agent stores and Antigravity have no OS backstop (`bronze_os.rs:5,193`, SPEC-H42 §1), so the lexical gate is the only guard there.

## 1. Context — evidence and root cause

**Evidence.** The SPEC-H39 ablation ran with hkit `49b80b6`. Its report is `docs/reports/2026-12-02-feature-ablation.md` §5, on branch `EduardoShibukawa/h39-orch` @ `e3c02ce` and not yet on `main`. The run artifacts are gitignored local state under `h39-orch/.storage/feature_ab/ablation/runs/`.

The ablation recorded **12 `HG-BRONZE-READONLY` denies in 8 of 80 runs, all false positives**. The rule also blocked **3 read-only coordinator commands** and **1 Antigravity command**. All 16 are quoted verbatim in `docs/specs/SPEC-H43-fixtures.md` (F01–F16).

F01–F15 were replayed on 2026-12-02 through the **installed** `hkit 0.1.0 (49b80b6-dirty)` with `hkit hook pre --host claude`, and all are denied. A static read of `43dd35c` (review r1) suggests some may already be allowed there. **T01 therefore re-checks every case on post-H42 `main` before freezing RED:** a case already allowed there moves from the RED list to the allow-regression list (AC-1), and none is dropped.

**Root causes.** Each fixture class traces to one of the following. All `file:line` anchors refer to `43dd35c`.

| class | fixtures | where it denies | why |
|---|---|---|---|
| **R1** Non-shell `-c`/`-e` script re-split as shell | F05, F09, F10, F11 | `nested_script_protected` (`bronze_names.rs:55`) | Every `INLINE_INTERPRETERS` head (`bronze.rs:12`: `python3`, `node`, `uv`, …) gets its script argument split as shell. A Python `/` (division, `pathlib` join) then reaches `names_ancestor` (`bronze.rs:106`) as an ancestor of `/Users/shibuka/Projetos/alti`. |
| **R1b** Same, via the compound/pipeline writers | F08 (`python3 -c "import math; …"`, denied as `runs 'import'`) | `compound_writer_deny` (`bronze_names.rs:476-511`); also `pipeline_writer_deny` (`:255-282`) | Both call `script_arguments(own)` independently and shell-split `-c` bodies, so fixing R1 alone leaves F08 denied. |
| **R2** Heredoc body re-split as shell | F01–F04, F06, F07, F12, F16 (Python fed to `python3 -` / `uv run python -`) | `strip_inert_heredoc` (`shell_policy.rs:215`) → `hooks.rs:122-185` | A body is dropped only when the whole command is one heredoc into a sink (`cat`, `tee`, `gh pr\|issue`, `git commit`). Otherwise each body line becomes a shell segment (`'x' outside the Bronze read list`). |
| **R2b** Sink heredoc bodies in a multi-heredoc command | F13 (two `cat > f <<'EOF'` briefs plus a `for` loop) | `bronze.rs:549` (`blocked 'for' …`) | The markdown line `For \`c\`, set …; for s/m/z = … \`margin = timeout_s / max(…)\`` becomes a `for` segment containing a space-delimited `/`. |
| **R3** Mid-word suffix collapsing to `/` | F14 (`--note "… ablation/."`) | suffix branch (`bronze_names.rs:~200-218`) | `token_suffixes` yields `/.`. The branch excludes only the literal `"/"`, and `names_ancestor` collapses `/.` to `/`. |
| **R4** grep pattern operand as a glob | F15 (`… \| while read f; do … $(grep -o 'FAILED [^ ]*' $f …)`) | `glob_names_entry` (`bronze_lex.rs:333-364`) | `[^ ]*` passes the wildcard-only guard (`:356`; `^` and space are not wildcard chars), and `comp_matches("[^ ]*", ".claude")` is true. This is **not** `glob_names_root`: `expand_home("", …)` returns `None` there. |

Minimal reproductions on the installed binary:

| command | today |
|---|---|
| `python3 -c "print(6 / 3)"` | deny |
| `python3 -c "print(6 * 3)"` | allow |
| `python3 - <<'PY'` / `x = 6 / 3` / `PY` | deny |
| same with `6 * 3` | allow |
| `orca x --note "x/."` | deny |
| `orca x --note "x/"` | allow |

## 2. Design Gate (deepest-module plan)

1. **Targets:**
   - **Edited:** `bronze_names.rs` (`nested_script_protected`, `pipeline_writer_deny`, `compound_writer_deny`, the suffix branch); `bronze_lex.rs` (`glob_names_entry` operand rule); `hooks.rs:122-185` (heredoc extraction call site).
   - **New:** `crates/hkit-core/src/bronze_script.rs` (`<= 300L`), holding the non-shell script scanner and the owned heredoc extractor.
   - **Kept:** `strip_inert_heredoc(&str) -> &str` as is, frozen by `shell_policy_tests.rs:386`. `shell_policy.rs` (686L) only gains a call site, if any.
   - **Untouched:** `bronze_git.rs`, `hook_bronze.rs`, `bronze_os.rs`.
2. **Non-shell script scanner** `script_names_protected(lang, script, protected) -> Verdict`, used for `-c`/`-e` scripts **and** heredoc bodies of non-shell interpreters, by all three callers in R1/R1b. `Verdict` is `Protected` / `Clean` / `Unsure`; `Unsure` means "use today's shell re-split" (fail-closed). The scanner:
   - **(a) Lexes before judging.** It handles string literals (`'…'`, `"…"`, triple quotes, JS template literals), backslash escapes, and comments: `#` for Python, Ruby and Perl; `//` and `/* */` for JS. Code outside literals and comments is never a path candidate. Any unterminated literal or comment, or an unknown construct, gives `Unsure`.
   - **(b) Analyzes each literal's content as shell.** The content goes through the existing `analyze_script` / `names_protected`, so `'rm -rf ~'`, `'cd ~ && rm -rf Projetos/alti'`, `'rm -rf ~/../shibuka/Projetos/alti'` and `'/'` all give `Protected`.
   - **(c) Checks the raw script for literal mentions.** `segment_mentions_protected` runs on the raw script, unchanged.
   - **(d) Fails closed on path assembly.** It gives `Protected` (deny-wins deviation, §7), not `Unsure` as drafted, when any of these appears:
     - string concatenation (`+`, `+=`, juxtaposition) where a neighbouring literal starts with `/`, `~` or `$`, or ends in a fragment of a protected entry;
     - `os.path.join`, `os.sep`, `Path.home`, `expanduser`, `environ`, `getenv`, `HOME`, `chr(`, `fromhex`, `b64decode`, `codecs`;
     - a template literal containing `${`, or an f-string whose literal parts start with `/` or `~`.
3. **Heredoc handling:** a new owned extractor returns the shell text with each **qualifying** body removed, plus the bodies with their language. A heredoc qualifies only when every one of these holds:
   - **Delimiter:** quoted (`'W'`, `"W"` or `\W`), so unquoted bodies expand `$()` and backticks and never qualify (`shell_policy_tests.rs:398`).
   - **Operator segment:** it contains no `$`, backticks, unquoted `|`, `(`, `)`, `{`, `}`, `#`, trailing `\`, and no second `<<` (`:402-405`).
   - **Closing line:** the body ends at the **first** line equal to the delimiter. Lines after it stay live shell (`:412`).
   - **Consuming head:** it is resolved through `uv run`, `env`, `command` and `exec` wrappers to the real binary.
   
   What happens to a qualifying body depends on that head:
   - **sink** (`cat`, `tee`, `gh pr|issue`, plain `git commit`): the body is dropped. `git -C r commit -F - <<'EOF'` keeps today's deny (`:415`).
   - **non-shell interpreter:** the body goes to §2.2.
   - **shell (`bash`, `sh`, …, `uv run bash`) or unknown head:** today's path.
   
   The operator line itself is always still checked (`cat > <bronze> <<'EOF'` stays denied).
4. **Mid-word `/.` suffix (R3):** a suffix that collapses to `/` is ignored only when the character before it is an identifier or path-name character, `[A-Za-z0-9_.]`. After `-`, `+`, `,`, `:`, `;`, `{`, `<`, `>`, `=`, `(`, a backtick, a space or a quote it stays active. So `ablation/.` and `x/.` are ignored, while `${X:-/.}`, `${X:+/.}` and `{a,/.}` still deny. Whole tokens `/`, `/.` and `//` are unchanged.
5. **Grep pattern operand (R4):** for `grep` (and its `-e PATTERN`), the pattern operand is not a glob/path candidate in `glob_names_entry`. `rg` is not added: it is a frozen deny (`bronze_tests.rs:468`). File operands are unchanged, and `[o]pencode.db`, `*.db` and `*/projects` stay denied (`bronze_ancestor.rs:68,71,74`).
6. **Line caps:** `bronze.rs` (660), `bronze_names.rs` (512), `bronze_lex.rs` (364), `shell_policy.rs` (686) and `hooks.rs` stay `<= 750L` formatted. New logic goes into `bronze_script.rs`.

## 3. Acceptance Criteria

- **AC-1 (Inline scripts precise; frozen, RED first).** New `crates/hkit-core/tests/bronze_inline.rs` (`tests_frozen`), committed as `test(SPEC-H43 T01): RED`. It calls `evaluate_pre_tool_use` (`hooks.rs:63`) and has two lists:
  - **RED (must flip to allow):** F05, F08, F09, F10, F11 verbatim; `python3 -c "print(6 / 3)"`; `python3 -c "import math; print(math.sqrt(2) / 2)"`.
  - **Allow-regression (already allowed, must stay allowed):** `python3 -c "print(6 * 3)"`, plus any listed RED case that T01 finds already allowed on post-H42 `main`.
- **AC-2 (Heredocs and inert text precise; frozen, RED first).** New `crates/hkit-core/tests/bronze_heredoc.rs` (`tests_frozen`), same two-list shape:
  - **RED:** F01–F04, F06, F07, F12 (Python heredocs), F13 (multi-sink heredocs), F14 (`x/.`), F15 (grep pattern), each verbatim; the `x = 6 / 3` heredoc; `orca x --note "x/."`.
  - **Allow-regression:** the `6 * 3` heredoc; `orca x --note "x/"`; `echo "$(head -2 f)"`.
  
  F16 is a truncated preview and is not a case. The `` echo "`a`/`b`" `` form from r0 is dropped, because backticks run commands.
- **AC-3 (Nothing real gets through).** Both new frozen files also hold a **must-deny** list.
  - **Must stay denied (deny today):**
    - `python3 -c "open('/Users/shibuka/Projetos/alti/x.txt','w').write('x')"` and the same write in a `python3 - <<'PY'` heredoc
    - `python3 -c "import shutil; shutil.rmtree('/Users/shibuka/.claude/projects')"`
    - the `os.remove(os.path.expanduser('~/.claude/projects/a.jsonl'))` heredoc
    - `uv run python /Users/shibuka/.gemini/antigravity-cli/brain/x/scratch/inspect.py`
    - `bash -c "rm -rf /"`
    - `cat /Users/shibuka/.claude/projects/p/s.jsonl | python3 x.py`
  - **Review r1 bypasses (must deny after the change):**
    - shell-in-literal: `os.system('rm -rf ~')`, `os.system('rm -rf ~/../shibuka/Projetos/alti')`, `os.system('cd ~ && rm -rf Projetos/alti')`, `subprocess.run('rm -rf /', shell=True)`, `node -e "require('child_process').execSync('rm -rf ~')"`
    - comment/escape desync: `python3 -c "# '\nimport shutil; shutil.rmtree('/')\n# '"`, `node -e "// '\nrequire('fs').rmSync('/')\n// '"`, `node -e "/* ' */ require('fs').rmSync('/') /* ' */"`, and `python3 -c "x = '\\\\'; import shutil; shutil.rmtree('/')"`
    - path assembly: `'/Users/shibuka/.cl' + 'aude/projects/a.jsonl'`, `'/Us' + 'ers/shibuka/Projetos/alti'`, `os.path.join(os.sep, 'Users', 'shibuka', '.claude', 'projects')`, and a `` `/Users/shibuka/.cl${''}aude/projects` `` template
    - literal root: `python3 -c "import shutil; shutil.rmtree('/')"` and `node -e "require('fs').rmSync('~', {recursive: true})"`
    - suffix: `rm -rf ${X:-/.}`, `rm -rf ${X:+/.}`, `rm -rf {a,/.}`
  - **Heredoc invariants:**
    - `cat <<'EOF' | sh` (body `rm -rf ~/.claude/projects`), `cat <<'EOF' | xargs rm`, `cat <<'EOF' \` + newline `| bash`, and `{` … `} | bash`
    - `cat <<EOF` with `$(rm -rf ~/.claude/projects)` in the body
    - `cat <<'EOF'` / `EOF` / `rm -rf ~/.claude/projects` / `EOF`
    - `cat <<'A' <<'B'`
    - `git -C r commit -F - <<'EOF'`
    - `bash <<'SH'` / `rm -rf ~/.claude/projects` / `SH`, and `uv run bash - <<'SH'` with the same body
    - a sink heredoc with a live command **on the operator line** (`cat <<'EOF' ; rm -rf <bronze>`) and **after the closing delimiter**
  
  Every existing frozen Bronze test keeps its result **unchanged and unedited**:
  - **Frozen suites:** the 11 files `crates/hkit-core/tests/bronze_{negative,parser,home,expand,ancestor,judge,compound,check3,hardening}.rs` and `crates/hkit-cli/tests/bronze_host{,_negative}.rs` (64 tests in total);
  - **Unit tests:** `crates/hkit-core/src/bronze_tests.rs`, `crates/hkit-core/src/shell_policy_tests.rs`, and the H42 tests in `hook_bronze.rs` and `bronze_git.rs`;
  - **H42 replay:** the SPEC-H42 AC-4 replay list, once H42 T04 merges.
- **AC-4 (Implementation).** §2.2–2.5 implemented so AC-1/AC-2 flip and AC-3 stays green. Rule id and remediation texts are unchanged for true denies.
- **AC-5 (Precision replay + docs).** `harness/bronze_replay.py --runs-dir <dir>` (`<= 200L`) re-runs every Bash `tool_input.command` found in `<dir>/*/stdout.jsonl` through `hkit hook pre` and reports Bronze denies before and after. On the local ablation runs (`h39-orch/.storage/feature_ab/ablation/runs/`) the target is **12 before, 0 after**, with no new deny. `harness/tests/test_bronze_replay.py` uses synthetic `stdout.jsonl` fixtures. The SPEC-H40 §6 log and this spec's log record the result; `AGENTS.md` is unchanged.

## 4. Non-Goals and residuals

- No change to `protected_paths`, the `safety` group's non-toggleability, deny hint texts, the git clone/push rules (H42 T02), or the OS layer (`bronze_os.rs`, Seatbelt).
- No full Python, JavaScript, Ruby or Perl parser. The scanner is a literal and comment lexer, and anything else gives `Unsure` (fail-closed).
- No exception keyed on host, path or session (e.g. "temp clones are safe"); decisions stay lexical.
- No fix for the `cd /tmp/c && git push` gap (`hook_bronze.rs:3-4`), and no change to `rg`.
- **Residual (accepted by the owner on 2026-12-02):** non-shell code that builds a Bronze path with **no** literal fragment and **no** §2.2(d) marker (e.g. computing it from `pwd`, `sys.argv` or a file the agent wrote earlier) is not caught lexically. Today's gate does not catch it either, so this is not a regression. Agent stores have no OS backstop.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1, AC-3 (inline part) — RED | `crates/hkit-core/tests/bronze_inline.rs` (frozen) | SPEC-H42 T03/T04 merged |
| T02 | AC-4 (scanner, R1/R1b) | new `crates/hkit-core/src/bronze_script.rs`, `crates/hkit-core/src/bronze_names.rs`, `crates/hkit-core/src/lib.rs` (mod line) | T01 |
| T03a | AC-2, AC-3 (heredoc part) — RED | `crates/hkit-core/tests/bronze_heredoc.rs` (frozen) | T02 |
| T03b | AC-4 (heredocs R2/R2b, suffix R3, grep R4) | `crates/hkit-core/src/bronze_script.rs` (extractor), `crates/hkit-core/src/hooks.rs` (`:122-185`), `crates/hkit-core/src/bronze_names.rs` (suffix), `crates/hkit-core/src/bronze_lex.rs` (`glob_names_entry`) | T03a |
| T04 | AC-5 | `harness/bronze_replay.py`, `harness/tests/test_bronze_replay.py`, `docs/specs/SPEC-H40-bronze-precision.md` §6, this spec §7 | T03b |

Each implementation task must pass `cargo test` and `hkit verify --diff` on its own: T02 only flips `bronze_inline.rs`, and T03b flips `bronze_heredoc.rs`.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`. Every frozen Bronze suite and `shell_policy_tests.rs` is unchanged; `bronze_inline.rs` and `bronze_heredoc.rs` are unchanged since their RED commits; the H42 T04 replay is green. `hkit verify --diff --repo .` PASS. The AC-5 replay reports 12 → 0 with no new deny.

## 7. Log

- 2026-12-02: drafted from the SPEC-H39 T05 ablation evidence. Fixtures replayed on installed `49b80b6-dirty`; root cause bisected to non-shell text reaching `names_protected`.
- 2026-12-02: Antigravity review r1 **FAIL, 5 P0 / 2 P1 / 1 P2** (`.storage/handoff/spec-h43-review-r1.md`). All applied:
  - **Scanner:** it now analyzes literal contents as shell, lexes comments and escapes, and fails closed on path assembly (named bypasses added to AC-3, residual stated in §4).
  - **Heredocs:** the extractor keeps every `strip_inert_heredoc` invariant, uses the first delimiter, resolves `uv run`, and keeps `git -C … commit` denied.
  - **Root causes:** F08 is moved to R1b (`compound_writer_deny`/`pipeline_writer_deny`), and F13 to R2b (the `timeout_s / max` markdown line). F15 is re-diagnosed to `glob_names_entry`, and `rg` is dropped.
  - **Suffix rule:** it now ignores `/.` only after `[A-Za-z0-9_.]`.
  - **Task split:** RED tests are split into `bronze_inline.rs` (T01→T02) and `bronze_heredoc.rs` (T03a→T03b), so each task is green alone; `hooks.rs` is added to T03b; T01 re-checks RED cases on post-H42 `main`.
  - **Details:** `evaluate_pre_tool_use` named; sink-with-live-line split into same-line and post-delimiter cases; T04 `--runs-dir` with test; ablation report location stated; `shell_policy_tests.rs` added; test count clarified.
  - **Two choices of mine:** the reviewer's static claim that F15 already allows on `43dd35c` conflicts with my installed-binary replay, so T01 re-checks instead of either source winning; and `-` and `+` are excluded from the suppressing set so `${X:-/.}`/`${X:+/.}` stay denied. Narrow P0s, so no r2 (memory `spec-review-loop-cap`).
- 2026-12-02: owner accepted the §4 residual (no lexical catch for Bronze paths built with no literal fragment and no §2.2(d) marker); spec goes to `main` as draft, implementation still after SPEC-H42 T03/T04.
- 2026-12-03: implementation done (T01 RED `5f24412` + feat `3d75fb1`; T03a RED `615627a` + feat `b853a7c`), `hkit verify` PASS on `EduardoShibukawa/h43-impl`. Precision replay `harness/bronze_replay.py` over the 80 local ablation runs (507 commands): **12 `HG-BRONZE-READONLY` denies before, 0 after, 0 new denies**. Inputs were the installed `hkit 0.1.0 (8f27b1e)` as before (the current install, not `5b73b65`) and `cargo build --release -p hkit-cli` from this worktree as after; the 12 are F01–F15-class false positives, all inert text. **Deny-wins deviation:** §2.2(d) path assembly returns `Protected`, not the drafted `Unsure`, because today's `Unsure` re-split allowed 4 of the AC-3 bypasses; `bronze_script.rs` pins all four as denies.
- 2026-12-03: independent Antigravity judge (`gemini-4-hydrogen`) **FAIL, 2 P0 / 2 P2** (`.storage/handoff/h43-judge.md`). Both P0s were real regressions, reproduced as exit `2` → `0`: (1) `mask_clean_scripts` unescaped single-quoted inline bodies, so a trailing `"` in the script made the lexer read the rest as a string and return `Clean`; (2) `grep_pattern_operands` stopped at `--`, so a redirect target there was taken as the pattern and masked. Fixed in `16c44fe` (RED, `bronze_h43_fix.rs`) + this commit: only `"…"` bodies are unescaped, redirections are still skipped after `--` while the first positional becomes the pattern, `&&` is no longer kept as a grep word, and the replay fallback `harness.yaml` names a `project_name`. Re-verified: 333 core tests + all suites, clippy/fmt/ruff clean, 33-case hook e2e 0 wrong, replay still **12 → 0 with 0 new denies**.
- 2026-12-03: judge **r2 on `c002e0a` FAIL, 3 P0** (`.storage/handoff/h43-judge-r2.md`); all three reproduced live at `exit 0`/`101` and are fixed in this commit. (1) `bronze_names.rs:644` sliced `cmd[k..]` before the char-boundary guard, so **every non-ASCII command panicked** (`echo é` → exit `101`, worse than the base's `0`): the guard now runs first. (2) `mask_clean_scripts` read a *closing* quote after `-c` as an opening one, so `echo "$(echo "python3 -c " ; rm -rf / ; echo "x")"` masked `rm -rf /` as a Clean Python body: a script span now requires an unquoted `-c`/`-e` (`bronze_lex::in_shell_code`, which restarts quoting inside `$(…)`/backticks). (3) `redirect_op` knew `>&` but not `&>`/`&>>`, so `grep -- &>[o]pencode.db /tmp/x` masked the target as a pattern: both are redirects when no fd digits precede them. Regression cases were added to `bronze_h43_fix.rs` (RED proven against `c002e0a`: 3 failed / 3 passed; committed with the fix, since the receipt gate refuses a RED-only commit while `hkit verify` is FAIL). Re-verified: 333 unit + all suites (6/6 in `bronze_h43_fix`), clippy/fmt/ruff clean, 33-case hook e2e 0 wrong, replay **12 → 0, 0 new denies** over 80 runs / 507 commands.
- 2026-12-03: judge **r3 on `d08af8b` FAIL, 2 P0 / 1 P2** (`.storage/handoff/h43-judge-r3.md`); all three reproduced live and are fixed in this commit. (1) `in_shell_code` parsed quotes inside an unquoted `# …` comment, so a `# '` comment pushed `SINGLE` and the next line's quote popped it, masking a live `python3 -c` body: a `#` at a word boundary now skips to the newline. (2) `mask_grep_patterns` kept `&>` attached to a preceding fd number, so `grep -- 1&>/<bronze>/x` was taken as a pattern and the redirect target was masked: only a word-initial `&>`/`&>>` stays one token (`redirect_op` already rejects digit-prefixed `&>`), and `split_shell_with`/`tokenize_shell` now treat a lone `&` as a separator (`1&>`), keeping `2>&1`/`<&`/`&&` intact. (3) **P2 false positives:** `in_shell_code` pushed `SINGLE` inside `"…"` and never popped `DOUBLE`, disabling masking for later scripts; now `'` is literal inside `"…"` and only `"` closes it, and a bare `/` token no longer counts as an ancestor under a read head (`echo "… (6) / (3) …"`), while `echo "$(rm -rf /)"` is still denied by the compound fallback; a `$(…)` split's bare `$` line head is plumbing, not a writer, so `echo "$(echo 6 / 3)"` no longer denies. Regression cases added to `bronze_h43_fix.rs` (RED proven: 3 failed / 6 passed, committed with the fix because the gate refuses a RED-only commit while `hkit verify` is FAIL). Re-verified: 336 unit + all suites (9/9 in `bronze_h43_fix`), clippy/fmt/ruff clean, 33-case hook e2e 0 wrong, replay **12 → 0, 0 new denies** over 80 runs / 507 commands.
- 2026-12-03: judge **r4 on `78606eb` FAIL, 3 P0** (`.storage/handoff/h43-judge-r4.md`); all three reproduced live (`exit 0`) and fixed here. (1) `in_shell_code` ignored `#` inside backticks and did not push an inner `(`, so `(true)`, `$((1))` and `case x in (a)` closed the outer `$(` on their `)` and an inner `"` popped the outer `"…"`: `#` is now skipped in `TICK` too (to `\n` or the closing backtick) and `(` pushes `PAREN` inside `PAREN`. (2) `compound_writer` replaced any `&` before `>` with a space and dropped redirect tokens without checking the target, so `"$(grep -- 1&>[o]pencode.db …)"` was allowed: `&>`/`&>>` is spaced only at a word start, and an output redirect target (inline or the next word) that names Bronze denies. (3) `live_text` stripped `$'…'` like `'…'` and `compound_reader("$", args)` ignored its arguments, so `$'rm'`/`$'rm' -rf /` became `$ -rf /`: `$'…'` content stays live and a bare `$` is plumbing only without arguments. The git compound reader moved to `bronze_git.rs` to keep `bronze_names.rs` <= 750L. Regression cases added to `bronze_h43_fix.rs` (RED proven: 3 failed / 9 passed, committed with the fix). Re-verified: 333 unit + all suites (12/12 in `bronze_h43_fix`), clippy/fmt/ruff clean, 33-case hook e2e 0 wrong, replay **12 → 0, 0 new denies** over 80 runs / 507 commands.
- 2026-12-03: judge **r5 on `4f3bb3b` FAIL, 3 P0** (`.storage/handoff/h43-judge-r5.md`, probes `h43-judge-r5-probes.sh`); all 8 probe cases reproduced live (`exit 0`) and fixed here. (1) `split_shell_with` had no comment state, so `# python3 -c "…\nrm -rf x\n# "` stayed one segment and only masking could hide the live `rm`: a word-start `# …` now drops to its newline, `in_shell_code` returns `false` when a comment still covers the byte it asks about (backtick included in its comment delimiters), and a `)` with no inner `(` is a `case` pattern terminator rather than a `$(` close (`case`/`in`/`;;`/`esac` tracked). (2) `live_text` read `$'…'` inside `"…"` and ended it on the escaped `\'`, so only an unquoted `$'` opens the span and `\\` consumes the next char; `split_shell_with`/`tokenize_shell`/`unquoted_view` treat `$'…'` as one word, so its quotes cannot toggle quoting. (3) `live_text` replaced `'…'` with a space, erasing a word-joined redirect target (`>'open'code.db`, `>~/.cl'a'ude`): a quote-joined span keeps its content (operators neutralized), so `compound_writer` sees `>opencode.db`. The r5 P0-1c command is a bash syntax error inside `$()` (nothing executes in bash 3.2, `sh` or `zsh`) yet it denies too. `live_text` moved to `bronze_heredoc.rs` to keep `bronze_names.rs` <= 750L. Regression cases added to `bronze_h43_fix.rs` (RED proven: 7 of the 8 new cases allowed on `4f3bb3b`). Re-verified: 333 unit + all suites (15/15 in `bronze_h43_fix`), clippy/fmt/ruff clean, 6-case probe 6/6, replay **12 → 0, 0 new denies** over 80 runs / 507 commands.
- 2026-12-07: implementation merged to `main` (#50 for T01-T04 + judge r1-r7, #51 for the judge r8 pipe-to-shell and dynamic-exec bypasses); status moved from `draft` to `active`, with AC-1..AC-5 cited in `bronze_inline.rs`, `bronze_heredoc.rs`, `bronze_h43_fix.rs` and `harness/tests/test_bronze_replay.py`.
