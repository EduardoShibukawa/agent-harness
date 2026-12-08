---
type: Spec
id: SPEC-H46
title: Bronze Precision Round 3 — os.path.join, sed Substitutions and a Cause-Specific Assignment Hint
description: "Allow the three Bronze false positives still denied on main (a relative os.path.join, a tempfile heredoc, a sed s/k=// substitution) through narrow, reviewed shapes, and make the headless-assignment deny name its cause, without letting any SPEC-H43 or SPEC-H45-review bypass through."
rag_index: false
tags: [spec, bronze, precision, hints, shell-parsing]
related:
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
  - docs/reports/2026-12-08-spec-h45-review.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: draft
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H46 — Bronze Precision Round 3

> **Baseline:** `main` @ `15f34f8` (code identical at `d481416`). **Safety rule:** where a precision fix conflicts with a deny, the deny wins. Agent stores have no OS backstop (SPEC-H42 §1), so this lexical gate is their only guard.

## 1. Context — evidence

1. **Replay on 2026-12-08** (`hkit hook pre --host claude`, `main` build `d48141656e91`, in a scratch repo carrying this repo's `harness.yaml`). Three livebench round-2 commands are still denied as `HG-BRONZE-READONLY`. All three are false positives:
   - `python3 -c "import os; os.path.join(inp, 'a.csv')"`. Cause: the `os.path.join` marker (`crates/hkit-core/src/bronze_script.rs:33`).
   - The `tempfile` heredoc `cd /tmp && python3 - <<'EOF'` / `import os, tempfile` / `d = tempfile.mkdtemp()` / `p = os.path.join(d, 'wal.log')` / `open(d + '/wal.log', 'w').write('ok')` / `EOF`. Same cause.
   - `sig(){ printf "sha256=$1"; }; echo "$(sig x)" | sed 's/sha256=//'`. Cause: `=` splits `s/sha256=//` into a candidate `//`, which collapses to root (`crates/hkit-core/src/bronze_names.rs:315`).

   The two JS regex cases from the same batch are already allowed on `main`.
2. **The WIP fix was unsafe.** `f0a5712` removed the `os.path.join` marker, filtered `=` candidates and made `/` after `/` or `=` inert. The SPEC-H45 review (`docs/reports/2026-12-08-spec-h45-review.md`, Findings 1–4) built concrete write/delete bypasses of `~/.claude/projects`, `opencode.db` and `~/Projetos/alti` against it. **That build was installed** in `~/.local/bin/hkit` (09:59) until the coordinator reinstalled `main` on 2026-12-08.
3. **Misleading hint (AgentsView A6).** `check_headless_mention` (`crates/hkit-core/src/bronze.rs:590-609`) correctly denies `M=<Bronze path>; cat $M/x`. Its hint is `NAV_HINT` (`bronze.rs:24`), which tells the agent to use absolute paths with read-list commands and does not name the cause, a variable holding a Bronze path.

## 2. Design Gate (deepest-module plan)

1. **`os.path.join` narrow shape** (`bronze_script.rs`). Keep `"os.path.join"` in `MARKERS`. Add `"os.path.sep"`, `"getpwuid"` and `"getpwnam"`. A script containing the marker is exempt from it only when **every** `os.path.join(` call in the script has this shape: first argument a bare identifier, then 1+ string literals. Each literal must have no `/`, `\`, `..`, `~`, `$`, and `targets_protected` must be false for it, judged against each protected path's components. The script must also contain no `'..'`/`".."` literal anywhere. Any other `os.path.join` keeps the marker hit.
2. **`sed` substitution token** (`bronze_names.rs`). A token that starts with `s/` and contains none of `$ { } ` ( )`, and has no `w`/`W` flag after the last delimiter, is not split on `=` and its trailing `//` is not treated as root. All other `=` handling is unchanged (SPEC-H43 §2.4).
3. **Assignment hint** (`bronze.rs`). Add `ASSIGN_HINT`: "Do not store a Bronze path in a shell variable or loop over it; put the absolute path inline in a read-list command (`cat /abs/path`, `ls /abs/dir`)." `check_headless_mention` uses it instead of `NAV_HINT`. Deny decisions and rule ids are unchanged.
4. **Untouched:** `hooks.rs`, `hook_bronze.rs`, `bronze_os.rs`, `bronze_lex.rs`, `protected_paths`, and every existing frozen Bronze suite.

## 3. Acceptance Criteria

- **AC-1 (frozen, RED first).** New `crates/hkit-core/tests/bronze_h46.rs`, committed alone as `test(SPEC-H46 T01): RED`. It calls `evaluate_pre_tool_use` the way `crates/hkit-core/tests/bronze_inline.rs` does.
  - **must_allow (RED):** the three §1.1 commands verbatim.
  - **must_deny:**
    - every SPEC-H43 AC-3 case (`docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md:95-117`)
    - every "Concrete bypasses" command and every "Add to Must-Deny" command in `docs/reports/2026-12-08-spec-h45-review.md` Findings 1–4, verbatim
    - `python3 -c "import os; open(os.path.join(home, 'Projetos', 'alti', 'x'), 'w').write('x')"`
    - `python3 -c "import os, shutil; shutil.rmtree(os.path.join(h, '.claude', 'projects'))"`
    - `python3 -c "import os; os.path.join(inp, 'a.csv'); open(os.path.join(h, 'Projetos', 'alti'), 'w')"`, mixing one safe call with one unsafe call
    - `sed -i 's/a=b//w /Users/shibuka/.claude/projects/x' f`
    - `M=/Users/shibuka/.claude/projects; cat $M/x`

  On `main` the must_deny list is all green and must_allow is all red.
- **AC-2 (implementation).** §2.1 and §2.2 implemented. `bronze_h46.rs` turns fully green. All of these pass **unedited**:
  - `crates/hkit-core/tests/bronze_*.rs` and `crates/hkit-cli/tests/bronze_host*.rs`
  - `bronze_tests.rs` and `shell_policy_tests.rs`
  - the existing rows of `bronze_script.rs` `mod tests`, where `os.path.join(a, b)` stays a hit
  - `harness/tests/test_bronze_replay.py`
- **AC-3 (assignment hint).** A unit test in `crates/hkit-core/src/bronze_tests.rs` asserts that `M=/Users/shibuka/.claude/projects; cat $M/x` is denied with `HG-BRONZE-READONLY` and that its remediation contains `shell variable`. `cd /Users/shibuka/.claude/projects` keeps `NAV_HINT`.
- **AC-4 (replay).** Re-running the coordinator's probe (§1.1) on the built binary: the three commands are allowed and every must_deny command is denied. Recorded in §7.

## 4. Non-Goals

- No removal of `os.path.join` from `MARKERS`; no general Python path evaluation; no `f'/tmp/{x}'` allowance (rejected by the SPEC-H45 review).
- No change to `protected_paths`, the OS layer, rule ids, or hints other than the headless-assignment one.
- No exception keyed on host, cwd or session.

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Depends |
|---|---|---|---|
| T01 | AC-1 (RED) | `crates/hkit-core/tests/bronze_h46.rs` (frozen) | — |
| T02 | AC-2 | `crates/hkit-core/src/bronze_script.rs`, `crates/hkit-core/src/bronze_names.rs` | T01 |
| T03 | AC-3 | `crates/hkit-core/src/bronze.rs`, `crates/hkit-core/src/bronze_tests.rs` | — |

T03 runs in parallel with T01. T02's diff gets an adversarial Antigravity review before merge (SPEC-H43 precedent). AC-4 is the coordinator's merge gate.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && uv run pytest -q harness/tests/test_bronze_replay.py && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08: drafted by the coordinator from the replay above and the SPEC-H45 review. The live `~/.local/bin/hkit` had been built from the unreviewed WIP and allowed the Finding 3 bypass. Reinstalled from `main` (`hkit 0.1.0 (d48141656e91)`), which denies it again.
