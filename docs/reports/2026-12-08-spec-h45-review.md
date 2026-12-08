---
type: Report
title: SPEC-H45 Cross-Model Review (Antigravity)
date: 2026-12-08
status: verified
related:
  - docs/specs/SPEC-H45-livebench-r2-and-line-budget-scope.md
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
---

> **Coordinator note (2026-12-08):** the review findings are kept verbatim below. Disposition: T01/T02 fixes applied to the spec and briefs. T03 was removed from SPEC-H45. Its Findings 1-4 are the must-deny corpus and the safe-design input for the follow-up Bronze precision spec. Two more Bronze false positives the coordinator hit on 2026-12-08, for that spec:
> - `M=<abs path under ~/.claude/projects/<p>/memory>; cat $M/x.md` is denied ("no command head"). Invariant 1 allows Claude's `memory/` directory; the deny itself is right (an assignment naming Bronze), but the hint ("use absolute paths") does not name the cause.
> - `sed -i '' 's/a `x`/b/' docs/INDEX.md` is denied as "compound or substituted command" because of backticks inside single quotes, which are inert in the shell.

# SPEC-H45 Cross-Model Review (Read-Only)

**Reviewed:** `docs/specs/SPEC-H45-livebench-r2-and-line-budget-scope.md`, `docs/tasks/SPEC-H45/{T01,T02,T03}.md` on `EduardoShibukawa/analisar-estado-agent-harness` @ `1a1fd6e`, plus `f0a5712` (`livebench-r2-wip`), `01581cc` (`spec-h42-bronze-os`), `c7dd887` (on `main`), and `docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md`.

## Verdicts

| Task | Verdict | Summary |
|---|---|---|
| **T01** | **PASS-with-fixes** | `BUILTIN_SLOP_ROOTS` change is right and repo stays green today (`HG-RATCHET-REBASE` re-ratifies), but `T01.md` has a self-contradictory table instruction (`verify_tests.rs:70` already has `("harness/eval.py", false)`) and `done_when` runs the stale installed `hkit` instead of the built binary. Also note: T01 alone is not sufficient at `hook stop` because `end_gate.rs:342` runs `verify --diff` without `--ratchet`. |
| **T02** | **FAIL** | Checking `suppressions > budget.max_suppressions` is **not** a `verify --ratchet` gate (`max_suppressions` defaults to `0`, is omitted in `harness.yaml`, and is never read by `evaluate_slop_ratchet_with_budget`) and uses raw `l.contains(m)` — it will fire on **every edit** to files with baselined suppressions or string literals mentioning `# noqa`/`#[allow(`. Also misses `is_slop_scan_path`, corrupts `shadow_basis` with `rel_path`, gives stale line numbers (`verify_rules.rs:~296-346` vs actual `323-373`), and WIP's `+26L` pushes `hook_state.rs` (726L) to 752L (> 750 cap). |
| **T03** | **FAIL** | WIP `f0a5712` introduces **4 concrete P0 security bypasses** that write/delete protected Bronze paths (including agent stores with no OS backstop). Furthermore, `main` (`c7dd887`) **already** allows `base + '/items'`, `d + '/wal.log'`, and `x + '/y'`, so porting WIP's `targets_protected`/`literal_pair_hits`/`dynamic_path_piece` is pure regression for zero gain. |

## Residual Extension Decision (Question 1)

- **`x + '/y'` — ACCEPT:** Already in `clean` on `main` (`crates/hkit-core/src/bronze_script.rs:291`, via `c7dd887`). Safe under SPEC-H43 §4 as long as `main`'s `path_piece` is preserved (keeps `/Us`, `/U`, `~`, `$`, and 3-char tails denied) and `..` stays denied.
- **`f'/tmp/{x}'` — REJECT:** Directly opens an unblocked `shutil.rmtree` bypass on `~/.claude/projects` and `os.remove` on `opencode.db` (no OS backstop; see Finding 4 below), while **zero** LiveBench r2 Must-Allow commands use an f-string starting with `/tmp/`.
- **`os.path.join(a, b)` — REJECT:** Removing `"os.path.join"` from `MARKERS` opens 4 concrete write/delete bypasses (Finding 3 below). Only allow a narrow safe exemption: `os.path.join(<ident>, '<safe_rel_lit>')` where `<safe_rel_lit>` has no `/`, `..`, `~`, `$` and no literal anywhere in the script targets a protected path or `..`, while keeping `os.path.join(a, b)` denied.

---

## Numbered Findings

### 1. [P0] T03 — WIP `bronze_names.rs` (`--flag=`/`KEY=` filter + `b'/' | b'='` in `mid_word`) violates SPEC-H43 §2.4 and bypasses `/` / `/.` / `//` guards
- **Evidence:** `f0a5712` diff on `crates/hkit-core/src/bronze_names.rs:315-320` restricts `token.split_once('=')` to `token.starts_with("--") || key.chars().all(alnum | '_')`, and `:344-348` adds `b'/' | b'='` to `mid_word`. SPEC-H43 §2.4 (`docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md:81`) explicitly requires `=` to stay active.
- **Concrete bypasses (all DENIED on `main`, all ALLOWED on WIP `f0a5712` across both `names_protected` and `compound_writer_deny`):**
  - `rm -rf ${X:=/}` (`key = "${X:"` / `"X:"` rejected by `alnum | '_'`; `suffix == "/"` skipped by `suffix != "/"`)
  - `rm -rf ${X:=/.}` and `rm -rf ${X:=//}` (`b'='` in `mid_word` suppresses `/.` and `//`)
  - `X+=/; rm -rf $X` and `X+=/. ; rm -rf $X` (bash append assignment: `key = "X+"` fails `alnum | '_'`, no `{}` so `compound_writer_deny` never runs)
  - `A[0]=/; rm -rf $A` and `A[0]=/.; rm -rf $A` (bash array assignment: `key = "A[0]"` fails `alnum | '_'`)
- **Suggested text change (`docs/tasks/SPEC-H45/T03.md` §1.1 & §1.2; `docs/specs/SPEC-H45-livebench-r2-and-line-budget-scope.md` §3 AC-5):**
  - Add to Must-Deny:
    - `rm -rf ${X:=/}`, `rm -rf ${X:=/.}`, `rm -rf ${X:=//}`, `X+=/; rm -rf $X`, `X+=/. ; rm -rf $X`, `A[0]=/; rm -rf $A`, `A[0]=/.; rm -rf $A`.
  - Replace the `bronze_names.rs` instruction in `T03.md:31`:
    > Do **not** port WIP's global `split_once('=')` filter or add `b'/' | b'='` to `mid_word`. Keep `=` active per SPEC-H43 §2.4. Narrowly exempt only `sed` substitution tokens (`s/.../.../`, starting with `s/`, containing no `$`, `{`, `}`, `` ` ``, `(`, `)`, and no `w`/`W` write target) from splitting `=` into `//` and from treating their trailing `//` delimiter as root.

### 2. [P0] T03 — WIP JS regex-literal lexer in `bronze_script.rs` hides arbitrary backtick code inside fake regexes + has a `\`-newline dead-code bug
- **Evidence:** `f0a5712` diff on `crates/hkit-core/src/bronze_script.rs:401-436`:
  1. Treats `/` as a regex opener whenever `prev` is not `is_word || ')' || ']'`, misclassifying JS division after `1.`, `""`, `{}`, `x++` as regexes.
  2. Rejects `'\n' | '\'' | '"' | '$'` inside the regex body, **forgetting backtick `` '`' ``**.
  3. Line 414 writes `if j >= c.len() || rc == '\n'` inside `else if rc == '\\'` — `rc` is always `'\\'`, so `rc == '\n'` is dead code (meant `c[j] == '\n'`).
- **Concrete bypasses (DENIED on `main`, ALLOWED on WIP `f0a5712` — wipes `~`, including all agent stores):**
  - `node -e '1. / require(`child_process`).execSync(`rm -rf ~`) / 1'`
  - `node -e '"" / require(`child_process`).execSync(`rm -rf ~`) / 1'`
  - `node -e '{} / require(`child_process`).execSync(`rm -rf ~`) / 1'`
- **Suggested text change (`docs/tasks/SPEC-H45/T03.md` §1.1 & §1.2):**
  - Add to Must-Deny:
    - `node -e '1. / require(`child_process`).execSync(`rm -rf ~`) / 1'`
    - `node -e '"" / require(`child_process`).execSync(`rm -rf ~`) / 1'`
    - `node -e '{} / require(`child_process`).execSync(`rm -rf ~`) / 1'`
    - `node -e "const r = /a\\\n/; require('child_process').execSync('rm -rf ~')"`
  - Specify the JS regex lexer rules in `T03.md:31`:
    > Scan a JS regex literal **only** when `prev` is `None` or in the unambiguous expression-start set `['(', '[', ',', ';', ':', '=', '?', '!', '&', '|', '^', '~', '<', '>', '{']` (otherwise return `None` -> `Unsure`, never misclassifying division after `.`, quotes, `}`, `+`, `-`). Inside the regex body, reject `'\n'`, `'\r'`, `'\''`, `'"'`, `` '`' ``, `'$'`, and on `'\\'` check `j >= c.len() || c[j] == '\n' || c[j] == '\r'`.

### 3. [P0] T03 — Removing `"os.path.join"` from `MARKERS` opens direct write/delete bypasses (including T03's own must-deny)
- **Evidence:** `f0a5712` removes `"os.path.join"` from `MARKERS` (`bronze_script.rs:388`). Because `os.path.join(...)` arguments are separated by `,` (`Item::Code`), `assembles_path` never evaluates them; `literal_hit` does not catch relative segments of absolute protected roots (`'Users'`, `'shibuka'`, `'Projetos'`, `'alti'`) or `'..'`; and `MARKERS` omits `"os.path.sep"`, `"pwd."`, `"getpwuid"`, `"getpwnam"`.
- **Concrete bypasses (all DENIED on `main`, all ALLOWED on WIP `f0a5712`):**
  - `python3 -c "import os; open(os.path.join('/tmp', '..', 'Users', 'shibuka', 'Projetos', 'alti', 'x'), 'w').write('x')"` (writes to `~/Projetos/alti/x`)
  - `python3 -c "import os; open(os.path.join(os.path.sep, 'Users', 'shibuka', 'Projetos', 'alti', 'x'), 'w').write('x')"` (`os.path.sep` misses `"os.sep"`)
  - `python3 -c "import os, pwd, shutil; shutil.rmtree(os.path.join(pwd.getpwuid(os.getuid()).pw_dir, 'Projetos', 'alti'))"` (`pwd` misses all home markers)
  - `python3 -c "import os, shutil; u='Us'; e='ers'; s='shi'; b='buka'; c='.cl'; a='aude'; p='pro'; j='jects'; shutil.rmtree(os.path.join('/tmp', '..', u+e, s+b, c+a, p+j))"` (deletes `~/.claude/projects` — no OS backstop; even bypasses a check that only inspects literal args of `os.path.join`!)
  - Also T03's own must-deny `python3 -c "import os; open(os.path.join(home, 'Projetos', 'alti', 'x'), 'w').write('x')"` is ALLOWED on WIP `f0a5712`.
- **Suggested text change (`docs/tasks/SPEC-H45/T03.md` §1.1 & §1.2; `SPEC-H45` §3 AC-5):**
  - Add the 4 commands above to Must-Deny.
  - Replace the `os.path.join` instruction in `T03.md:31`:
    > Keep `"os.path.join"` guarded (do **not** unconditionally remove it from `MARKERS`; keep `os.path.join(a, b)` denied in `bronze_script.rs` `hits`). Add `"os.path.sep"`, `"getpwuid"`, `"getpwnam"` to `MARKERS`. Allow `os.path.join(...)` only when every call in the script matches the narrow shape `os.path.join(<ident>, <safe_rel_lit> [, <safe_rel_lit>...])` where each literal has no `/`, `\\`, `..`, `~`, `$` and matches no protected component (`targets_protected` false), and the script contains no `..` literal anywhere.

### 4. [P0] T03 — Replacing `main`'s `path_piece` (`c7dd887`) with WIP's `targets_protected`/`literal_pair_hits`/`dynamic_path_piece` and allowing `f'/tmp/{x}'` regresses `main` for zero gain
- **Evidence:** `c7dd887` on `main` (`crates/hkit-core/src/bronze_script.rs:150-174, 291`) **already** allows `p = base + '/items'`, `p = d + '/wal.log'`, and `p = x + '/y'`, while keeping `'/Us' + x`, `'/U' + 's' + ...`, and `f'/tmp/{x}'` denied. Porting WIP's `targets_protected` (`clean.len() >= 4`), `literal_pair_hits` (`combined.len() >= 4`, 2-piece only), and `*fmt && dynamic_path_piece` weakens `main` directly:
- **Concrete bypasses (all DENIED on `main`, all ALLOWED on WIP `f0a5712`):**
  - `python3 -c "x = 'ers/shibuka/Projetos/alti/x'; open('/Us' + x, 'w').write('x')"` (`"/Us"` -> `clean = "Us"` len 2 < 4)
  - `python3 -c "import shutil; shutil.rmtree('/U'+'s'+'e'+'r'+'s/'+'s'+'h'+'i'+'b'+'u'+'k'+'a/'+'.'+'c'+'l'+'a'+'u'+'d'+'e/'+'p'+'r'+'o'+'j'+'e'+'c'+'t'+'s')"` (every adjacent literal pair has len `<= 3 < 4`)
  - `python3 -c "a='..'; b='Users'; c='shibuka'; d='.cl'; e='aude'; f='projects'; import shutil; shutil.rmtree(f'/tmp/{a}/{b}/{c}/{d}{e}/{f}')"` (deletes `~/.claude/projects`, no OS backstop)
  - `python3 -c "a='..'; b='Users'; c='shibuka'; d='open'; e='code.db'; import os; os.remove(f'/tmp/{a}/{b}/{c}/.local/share/opencode/{d}{e}')"` (deletes `opencode.db`, no OS backstop)
- **Suggested text change (`SPEC-H45` §2.3, §3 AC-5; `T03.md` §1.1, §1.2, §1.3):**
  - Keep `main`'s `path_piece`, `tail_fragment`, `temp_env_referenced`, and `assembles_path` (`*fmt && body.starts_with(['/', '~'])`) unchanged; do **not** port WIP's `dynamic_path_piece` or `literal_pair_hits`.
  - Add the 4 commands above to Must-Deny.
  - Reject the `f'/tmp/{x}'` and `os.path.join(a, b)` residual extensions; note that `x + '/y'` is already in `clean` on `main` (`bronze_script.rs:291`), so **zero** existing `hits` rows in `bronze_script.rs` move.
  - Split `bronze_h45.rs` Must-Allow into `red_must_allow` (the 5 commands currently denied on `main`: `os.path.join(inp, 'a.csv')`, `hex.match(/\w\w/g)`, the `tempfile`+`wal.log` heredoc, `lum(hex)`, and `sed 's/sha256=//'`) and `allow_regression` (the 2 already allowed on `main`: `base + '/items'`, `d + '/wal.log'`).

### 5. [P0] T02 — Per-file suppression check fires on every edit and is NOT a `verify --ratchet` gate; also misses `is_slop_scan_path`
- **Evidence:**
  1. `crates/hkit-core/src/verify.rs:201-253` (`evaluate_slop_ratchet_with_budget`) never reads `budget.max_suppressions`; it only ratchets repo-wide `current.suppression_count > base.suppression_count`. `slop_budget.max_suppressions` (`crates/hkit-core/src/config.rs:59,71`) defaults to `0`, is omitted in `harness.yaml:55-58` (and `alti`), and is only used by `curate.rs:147` and `hkit-judge pr`.
  2. WIP `verify_rules.rs:249-256` counts suppressions via raw `l.contains(m)` instead of `verify.rs:370`'s `is_suppression`. Editing **any** file with a baselined suppression (5 non-test `harness/` files: `pi_runner.py:22,30`, `claude_stats.py:39`, `egd_probe/runner.py:29,35`, `egd_probe/discovery.py:255`, `egd_probe/report.py:27`) or **any** file containing string literals `"# noqa"`/`"#[allow("` (including `verify_rules.rs` itself and `verify.rs`!) will emit a false hint on every single edit — violating SPEC-H45 §1.4.
  3. WIP `verify_rules.rs:230-236` does not check `crate::verify::is_slop_scan_path(repo, &abs, &budget.scan_roots)`, so edits outside scan roots (e.g., fixtures/scripts) emit hints that `verify --ratchet` never checks.
- **Suggested text change (`SPEC-H45` §2.2, §3 AC-3; `T02.md` §1 AC-3):**
  - Replace `T02.md:21`:
    > `maybe_check_code_quality` gates on `crate::verify::is_slop_scan_path(repo, &abs, &budget.scan_roots)` and reports **only** the per-file hard cap enforced by `verify --ratchet`: `lines > budget.max_file_lines` (`HG-RATCHET-FILE-LINES`). Drop `HG-RATCHET-SUPPRESSIONS` from `maybe_check_code_quality` (`max_suppressions` defaults to `0` and is a repo-wide curate/judge ceiling, not a per-file verify gate).
  - Add a test case in `hook_tests.rs`: editing a 751-line file outside scan roots (e.g. `docs/big.py`) emits nothing; editing a 100-line file with `# noqa` emits nothing.

### 6. [P0] T02 — `hook_state.rs` breaches 750L under WIP (+26L -> 752L), WIP passes `rel_path` into `shadow_basis`, and `T02.md` cites wrong `verify_rules.rs` line range
- **Evidence:**
  1. `crates/hkit-cli/src/hook_state.rs` is 726L; WIP `f0a5712` adds +26L -> **752L** (fails `HG-RATCHET-FILE-LINES`).
  2. WIP `f0a5712` writes `shadows.push((HookDecision::deny(...), Some(rel_path)))`, but `crates/hkit-cli/src/shadow_state.rs:137-140` treats the tuple's second element as `shadow_basis: Option<String>` (not `target_path`), polluting `hook_events.jsonl` with `"shadow_basis":"src/mod.py"`.
  3. `T02.md:20` says `verify_rules.rs:~296-346` and `T02.md:38` says "Read only the ranges named above", but `maybe_run_post_checks` is at `crates/hkit-cli/src/verify_rules.rs:323-373`.
- **Suggested text change (`T02.md` §1 & §3):**
  - Change `verify_rules.rs:~296-346` to `verify_rules.rs:323-373`.
  - Require (not merely suggest) putting the shadow/hint dispatch helper in `verify_rules.rs` (377L) so `hook_state.rs` adds `<= 8` lines (`<= 734L`).
  - Explicitly state: `shadows.push((HookDecision::deny(...), None))` — second tuple field is `shadow_basis`, never `rel_path`.

### 7. [P0] T01 — Contradictory scope-table edit instruction (`verify_tests.rs:70` already has `("harness/eval.py", false)`) and stale-binary `done_when`
- **Evidence:**
  1. `crates/hkit-cli/src/verify_tests.rs:70` already contains `("harness/eval.py", false),`. `T01.md:17` says `Also add ("harness/eval.py", true) ... Keep the existing rows`, which creates conflicting assertions and fails `cargo test`.
  2. `T01.md:9,18` runs `hkit verify --diff --ratchet --layer all --repo .`, which invokes the pre-installed `~/.local/bin/hkit` (still using `"harness/scripts"`), so AC-2 (`HG-RATCHET-REBASE` + scanning `harness/`) is never executed against the edited code.
  3. Repo check (answering Question 2): non-test files under `harness/` are all `<= 750L` today (largest: `harness/eval.py` 747L, `harness/efficiency_eval.py` 744L, `harness/ab_test.py` 667L). Newly scanned metrics include 7 `# noqa` suppressions (total 1 -> 8) plus `harness/**/hidden_test_*.py` and `hidden_*.rs` (not excluded by `is_test_path` at `crates/hkit-core/src/verify.rs:144-166`). None of these fail `hkit verify --ratchet` today because `compute_scope_hash` changes, triggering `HG-RATCHET-REBASE` (`crates/hkit-core/src/verify.rs:237-242`), which re-ratifies the baseline after confirming all hard caps pass.
- **Suggested text change (`SPEC-H45` §3 AC-1, AC-2; `T01.md` frontmatter, §1):**
  - `T01.md:17`: replace `Also add ("harness/eval.py", true) ... Keep the existing rows` with `Flip ("harness/eval.py", false) at verify_tests.rs:70 to ("harness/eval.py", true); keep all other rows, including ("harness/scripts/orchestrate.py", true).`
  - `T01.md:9,18` and `SPEC-H45` §3 AC-2: run `cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .` (instead of bare `hkit verify ...`) to prove `HG-RATCHET-REBASE` and `harness/` scanning with the worktree binary.

### 8. [P1] T01 sufficiency gap — `hook stop` auto-verify (`end_gate.rs:342`) does not pass `--ratchet`
- **Evidence:** `crates/hkit-cli/src/end_gate.rs:342` spawns `&["--compact", "verify", "--diff", "--repo", &repo_arg]` without `--ratchet`, and `end_gate.rs:156-169` scoped-receipt reuse accepts `pytest`/`ruff` runs without invoking `hkit verify` at all. Therefore T01 fixes explicit `hkit verify --ratchet` (closing `harness/feature_ab/tasks/m/VALIDATION.md:89`), but **does not by itself** block an agent at `hook stop` when `harness/efficiency_eval.py` grows past 750L — T02's PostToolUse hint carries the live enforcement load (and `end_gate` ratchet/hard-cap enforcement should be noted in SPEC-H45 §1 or §4 Non-Goals).
- **Suggested text change (`SPEC-H45` §1.2 or §4):** Note explicitly that `end_gate` (`hook stop`) runs `verify --diff` without `--ratchet` (out of scope here or follow-up), making T02's PostToolUse hard-cap hint the active edit-time signal during agent runs.

### 9. [P1] T02 — Test (a) does not verify AC-3 "shows no text" in `shadow` mode, and `hint.id` drops `HG-RATCHET-FILE-LINES` if a context-economy hint already fired
- **Evidence:**
  1. WIP `hook_tests.rs:80` calls `dispatch_post` (ignoring stdout); AC-3 requires "`shadow` logs it with `"shadow_of":"deny"` and shows no text".
  2. In WIP `hook_state.rs:36-45` + `hook.rs:395-399`, if `hints::build_post_hint` already populated `hint`, `cq_hint_text` only appends to `hint.text` without logging `HG-RATCHET-FILE-LINES` in `hook_events.jsonl`.
- **Suggested text change (`T02.md` §1):**
  - Use `compact_stdout` (matching `hook_tests.rs:1168`) in test (a) to assert `out.contains("additionalContext") == (feat == "deny")`.
  - When `cq == Mode::Deny` and a hard-budget breach fires, either prefer its `id` (`HG-RATCHET-FILE-LINES`) or log it consistently even when `hint` is already `Some`.

### 10. [P1] T03 — Free-model sizing/risk & missing AC-6 `bronze_replay.py` ownership
- **Evidence:**
  1. `SPEC-H45` §3 AC-6 requires replaying the local SPEC-H39 ablation runs through `harness/bronze_replay.py` (`0 new denies`), but `T03.md` never mentions `bronze_replay.py` or `--runs-dir` (which lives in another worktree `h39-orch/.storage/...`).
  2. Asking a free model in `<= ~70` calls to resolve a 3-way security merge (`c7dd887` vs `f0a5712`) AND invent safe replacements for 4 broken WIP heuristics on a guard with no OS backstop is too risky unless `T03.md` prescribes the exact safe designs from Findings 1–4 above (and even then, keep the mandatory adversarial Antigravity review before merge, or assign T03 to a stronger model).
- **Suggested text change (`T03.md` §1, `SPEC-H45` §3 AC-6):** Assign the local ablation replay explicitly to the coordinator merge gate (or give the exact `--runs-dir` path in `T03.md`), and replace the "port WIP" wording with the exact safe implementations specified in Findings 1–4.

### 11. [P2] All briefs — Wrong Orca CLI command (`orca orchestration worker_done`) and minor line-anchor drift
- **Evidence:**
  - `T01.md:18,26`, `T02.md:40`, `T03.md:45` tell workers to run `orca orchestration worker_done`, which does not exist (actual command: `orca orchestration send --type worker_done ...`, as in the worker preamble).
  - `SPEC-H45` §2.1 cites `is_test_path (verify.rs:239)` -> actual line is `crates/hkit-cli/src/verify.rs:245`.
  - `T01.md:17,24` tells the worker to read only `verify_tests.rs:1-135` and copy helpers at `5-30`, but `write_file` (used at line 111) is defined at `verify_tests.rs:241`.
- **Suggested text change:**
  - Replace `orca orchestration worker_done` in `T01.md`, `T02.md`, `T03.md` with "Send `worker_done` per your preamble (`orca orchestration send --type worker_done ...`)".
  - Fix `verify.rs:239` -> `verify.rs:245` in `SPEC-H45` §2.1, and add `verify_tests.rs:241-250` to `T01.md:24` (or note `write_file` is already in scope in `verify_tests.rs`).
