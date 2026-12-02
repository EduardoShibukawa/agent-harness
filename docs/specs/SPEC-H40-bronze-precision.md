---
type: Spec
id: SPEC-H40
title: Bronze Gate Precision and Hardening (own workspace, read-only shell forms, bypass closures)
description: "HG-BRONZE-READONLY was right in only 3 of 19 decided samples (SPEC-H37). After review r1 showed that allowing `cd` and `for` loops opens bypasses, this spec only does the safe part: Antigravity's own brain/<uuid> artifacts via file tools (host-checked), two parser bugs (sqlite3 redirect stripping, git --git-dir), and a better deny hint for `cd`/`for` so agents switch to absolute read-list commands. Review of the implementation also found and closed pre-existing bypass classes (bare assignment, home spellings, globs and `cd` into ancestors, ancestor writes), so this is a security change, not only a precision fix."
rag_index: false
tags: [spec, bronze, safety, precision, hooks, false-positives, subtraction, hardening, security]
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
- Named residuals (not closable Sans-IO, owner-acknowledged): cwd kept by the host shell across separate tool calls; `cd ..`, `cd -`, relative or variable `cd`; relative globs; tools with their own dir option (`env -C`, `make -C`, `tar -C`, `find -execdir` from a non-ancestor); archive extraction; directories that only contain a single-name entry (`opencode.db`, e.g. `rm -rf ~/.local/share/opencode`); other variables (`$USERPROFILE`, `~+`, `~-`) and command substitution (`$(echo ~)`); brace-leading absolute paths (`{/Users/x,y}/…`); glob tokens inside non-leading token suffixes; shell functions; any UUID-shaped Antigravity `brain/<uuid>/` folder (no session match).
- Accepted false positives of the hardening (fail-closed): `cp x ~`, `cp x ~/`, mutating `~/.claude` or `~/.gemini` as a whole, `cd ~ && <anything>`, `cd` into an ancestor followed by anything (e.g. `cd ~/orca && ls`), reads written with `$HOME`, `replace()` in sqlite SQL, a literal quoted `"~/…"` path, any dir whose trailing component is named like a relative entry's first component (`.claude`, `.gemini`, `.pi`), `*.db`-style globs (match `opencode.db`), head-less `X=~` assignments.

- **argv spelling (follow-up, not a blocker):** wrapper and flag forms beyond the common ones tested (`env`/`builtin`/`command`/`exec`, `-c`/`-S`/`--split-string`/`-e` and combined short flags) are handled best-effort; a deliberately obfuscated argv (e.g. options built from variables, `getopts` loops, symlinked wrappers) is outside this spec and belongs to a follow-up if it shows up in real sessions.

## 4. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-4 frozen suite (RED), AC-1 | `crates/hkit-core/src/lib.rs` (`PreToolInput.host`), `crates/hkit-cli/src/hook.rs` (host: None on literals only; plumbing is T01b), `crates/hkit-core/src/hooks.rs` (`:70-90`), `crates/hkit-core/src/allowlist.rs`, `crates/hkit-core/src/hook_payload.rs` (single-file tool list only), new `crates/hkit-core/tests/bronze_negative.rs` (frozen; a Cargo integration test so the RED commit stages only the frozen path, SPEC-H28), every `PreToolInput` literal (incl. `shell_policy_tests.rs`) | — |
| T01b | AC-1 | `crates/hkit-cli/tests/bronze_host.rs` (frozen), `crates/hkit-cli/src/hook.rs` (host from `host_kind` on the flag and payload paths) | T01 |
| T02 | AC-2, AC-3 | `crates/hkit-core/tests/bronze_parser.rs` (frozen), `crates/hkit-core/src/bronze.rs` (`:325-370`, `:440-573`), `crates/hkit-core/src/bronze_git.rs`, `crates/hkit-core/src/hooks.rs` (bare-assignment deny) | T01b |
| T02b | AC-4 | `crates/hkit-core/tests/bronze_home.rs` (frozen), `crates/hkit-core/src/bronze.rs`, `crates/hkit-core/src/bronze_lex.rs` (`~/`, `~name/`, `$HOME/`, `${HOME}/` spellings) | T02 |
| T02c | AC-4 | `crates/hkit-core/tests/bronze_expand.rs` (frozen), `crates/hkit-core/src/bronze.rs`, `crates/hkit-core/src/bronze_lex.rs`, `crates/hkit-core/src/hooks.rs` (globs/braces, `cd`/`pushd` into an ancestor) | T02b |
| T02d | AC-4 | `crates/hkit-core/tests/bronze_ancestor.rs` (frozen), `crates/hkit-core/src/bronze.rs`, `crates/hkit-core/src/bronze_lex.rs` (ancestor writes, `find` actions, relative-entry globs) | T02c |
| T03 | AC-4 docs + precision replay | `AGENTS.md`, `docs/specs/SPEC-H40-bronze-precision.md` (§3 residuals, §4 table, §6 log, frontmatter) | T02d |

## 5. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`; the AC-4 frozen suite unchanged since its RED commit; `hkit verify --diff --ratchet --layer all` PASS.

## 6. Log

- 2026-12-01: drafted by the top coordinator from the SPEC-H37 precision sample and the raw deny events.
- 2026-12-01: Antigravity review r1 FAIL (3 P0, 2 P1, 2 P2; `.storage/handoff/spec-h40-review-r1.md`). Scope cut instead of patching: `cd`/`for` stay denied with a teaching hint (P0-1/2), shell write exceptions removed, host plumbing + single-segment + lowercase + session-match for the Antigravity exception (P0-3), `--git-dir`/`--work-tree` set `bronze_repo` (P1-4), sqlite3 redirect-strip bug and corrected §1 facts (P1-5). Structural for a safety gate → r2 before dispatch.
- 2026-12-01: Antigravity review r2 FAIL (0 P0, 3 P1, 1 P2; `.storage/handoff/spec-h40-review-r2.md`); all r1 P0s closed. Applied by simplifying: session matching dropped (residual risk in §3), `apply_patch` excluded, hint chosen before the non-plain branch and `while` dropped, edge guards (brain components, `..` before collapse, trailing `/`, `-C` cannot clear `bronze_repo`). Narrow → dispatch without r3 (memory `spec-review-loop-cap`).
- 2026-12-01: implementation done by `claude-sonnet-5-5` workers (free models were out of quota), RED first, tests frozen per task: T01 RED `80d92a7` (feat `2ee6c74`, fix `45be6ae`); T01b RED `77552a6` (feat `826dc69`, refactor `3660306`); T02 RED `8c44a02` (feat `ad33921`, fix `5139db4`); T02b RED `325bfaf` (feat `37d5c48`); T02c RED `6963a7e` (feat `8d7ad09`); T02d RED `c9a54e1` (feat `389b682`, merge `8609759`).
- 2026-12-01: owner decision, option A (T02): a head-less assignment segment naming Bronze is denied; pre-existing bypass `f=<bronze>/x; cat /dev/null > "$f"`, found reviewing T02.
- 2026-12-01: owner decision, option A (T02b): `~/`, `~name/`, `$HOME/`, `${HOME}/` spellings of the absolute roots count as Bronze; pre-existing bypass (`rm ~/Projetos/alti/x` was allowed, installed hkit too); quoted tilde denied (fail-closed).
- 2026-12-01: owner decision, option A (T02c): globs/braces whose literal prefix reaches an absolute root, and `cd`/`pushd` into an ancestor followed by another segment, count as Bronze; pre-existing (`rm …/al*/x`, `cd ~ && rm Projetos/alti/x`).
- 2026-12-01: owner decision, option A (T02d), scope closed after it: writes to an ancestor of a protected root, `find` actions on an ancestor, and component globs over relative entries count as Bronze; pre-existing (`rm -rf ~`, `rm -rf ~/.claude`, `mv ~/.gemini …`). A glob window made only of wildcards never counts, so `rm -rf build/*` stays allowed. The named residuals are in §3. The final judge should review this spec as a security change (precision plus hardening), not only a precision fix.
- 2026-12-01: precision replay (offline). Inputs: 56 `HG-BRONZE-READONLY` rows (this repo's `.storage/harness/hook_events.jsonl` 40, archived worktrees 16). Each replayable row ran through the final `target/debug/hkit hook pre --host <row host> --require-harness-yaml` with a temp `--repo` (1-line `harness.yaml`; never the installed hkit); script and output in `.storage/handoff/h40-t03-replay/` (gitignored). Replayable = complete `payload_preview` (`redacted_cmd` under the 200-char cap, or a `path`): 19 of 56; the other 37 have a null or truncated preview and are not replayed. Labels (§1.1 classes): TP = really mutates Bronze (6: `git -C <alti> worktree add` x 3 and `worktree remove --force` x 3); FP = read-only or the agent's own artifact (13); unclear 0. Before (recorded): 19 denied, TP 6 / FP 13, precision 6/19 = 0.32. After (final gate): 12 denied, TP 6 / FP 6 / unclear 0, precision 6/12 = 0.50; **every TP is still denied** (0 allowed). FPs now allowed (7): 5 Antigravity own `brain/<uuid>/…` artifacts and 2 Claude `memory/` writes. FPs still denied (6): `for`/`cd` into memory (2) and `cd <alti> && <read-only>` (3), by design (§1.2, the hint teaches the allowed form), plus `sqlite3 <opencode.db> "select …"` without `-readonly` (1, outside this spec). Extended sample (+10 Antigravity `write_file` rows that lack a preview but record `tool_name` and `target_path`, so the full input is known): 29 replayable, before TP 6 / FP 23 = 0.21, after 12 denied, TP 6 / FP 6 = 0.50 (all 10 allowed). Small hand-labeled sample: treat 0.50 as an estimate; the remaining FP denies are mostly the deliberate `cd`/`for` cases.
- 2026-12-02: independent Antigravity review of the implementation (`gemini-4-hydrogen-high`, `.storage/handoff/h40-pr-review.md`): **FAIL, 6 P0 / 2 P1 / 2 P2**. Every P0/P1 was a real bypass reachable with standard spellings, so all were fixed here: home spellings expanded before `collapse` (`~/../<user>/…`); `target_path` and `prefix_hits_protected` collapsed before matching; nested `sh -c`/`bash -c`/`eval`/`$(…)` scripts re-split and checked recursively; multi-path `apply_patch` carries `target_paths` and every path is checked; `sqlite3` SQL with a newline is rejected (`.shell`/`.output` injection); `cd`/`pushd` options skipped up to `--` (`-LP`, `-e`, `pushd -n`); `--host antigravity` honours `--cmd/--tool/--path`; `git -C <ancestor>` and `git worktree add <ancestor>` count as Bronze; explicit `--host opencode` no longer sniffs Antigravity keys; `filePath`/`target_path` are read. New regression suites: `crates/hkit-core/tests/bronze_hardening.rs` (8) and `crates/hkit-cli/tests/bronze_host_negative.rs` (3); the six frozen suites are untouched. The new name-matching block moved to `crates/hkit-core/src/bronze_names.rs` to keep `bronze.rs` at 645L.
- 2026-12-02: independent Antigravity review r2 (`.storage/handoff/h40-pr-review-r2.md`): all 10 r1 findings closed on their reproducers; **2 P0 / 4 P1 / 1 P2** new. Fixed: callers pass raw paths to `path_hits_protected` (the function expands home before collapsing), so `~/../…` no longer re-opens for file tools/redirects; `env -S`/`--split-string` scripts are scanned and `builtin`/`command` wrappers resolve the real head; CLI flags no longer drop a stdin payload; brace groups expand before matching; `git add <absolute or home-form Bronze path>` is denied; unified-diff `+++`/`---` and `multiedit.edits[]` paths feed `target_paths`. One r2 repro was not reproducible as stated (`~/sub/{a/b,c}/../../u/fakebronze/x` does not resolve to the protected root); the absolute form is covered by the new test. hook_payload stays at 749L; new tests: 13 + 6.
- 2026-12-02: independent Antigravity review r3 (`.storage/handoff/h40-pr-review-r3.md`): all 7 r2 fixes closed; **0 P0 / 2 P1** new. Fixed: `env` options (`-i`, `--ignore-environment`, `-u`, `-C`) are skipped so the real head resolves (and a read through `env` is no longer mis-denied), `-S`/`--split-string` attached forms are detected, script scanning now analyzes each `-c`/`-S` argument directly instead of flattening the segment, and a `--path` flag no longer clears `target_paths` from a stdin patch payload. New tests: 14 core + 7 CLI.
- 2026-12-02: independent Antigravity review r4 delta (`.storage/handoff/h40-pr-review-r4.md`): the 2 r3 P1s closed; **0 P0 / 1 P1** new. Fixed: `script_arguments` again collects `eval`/`source` positionals, `node -e`/`--eval`, and combined short flags carrying `c`/`e` (`sh -ec`, `bash -lc`, `bash -xc`, `zsh -ic`), which the r3 rewrite had dropped. New tests: 15 core + 7 CLI.
- 2026-12-02: independent Antigravity review r6 delta (`.storage/handoff/h40-pr-review-r6.md`): **PASS — 0 P0 / 0 P1 / 0 P2**, merge recommended. 6/6 r5 items closed; 10/10 regression probes pass (`sh -e -c "echo ok"`, `node -e`, `perl -e`, `sed -e`, `git -c`, `rm -rf build/*`, `git add data/x`, `cat <bronze>` allowed; `bash -lc "ls <bronze>"` fail-closed by design). Non-blocking residuals: `node --eval="…"` attached form, `eval_flag` token-wide scan, `php`/`lua` not in `INLINE_INTERPRETERS`, and obfuscated argv (§3 follow-up). Final state: 568 tests green, frozen suites unchanged, all touched files <= 750L, `hkit verify` PASS `[blake3:7165b5563218]`.
