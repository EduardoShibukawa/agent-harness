---
type: Spec
id: SPEC-H46
title: Bronze Hints That Name the Cause and Teach the Rewrite
description: "Keep every HG-BRONZE-READONLY decision unchanged, and make the four denies whose hint misattributes the cause (inline-script path assembly, heredoc path assembly, headless assignment, root-collapse token) say what triggered and which allowed rewrite to use."
rag_index: false
tags: [spec, bronze, hints, agentsview-a6]
related:
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
  - docs/reports/2026-12-08-spec-h45-review.md
created: 2026-12-08T00:00:00Z
updated: 2026-12-08T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs: [AC-1, AC-2, AC-3, AC-4]
---

# SPEC-H46 — Bronze Hints That Name the Cause and Teach the Rewrite

> **Baseline:** `main` @ `15f34f8` (Bronze code identical at `925a296`). **Hard rule:** no allow/deny decision changes. Only the `reason` and `remediation` strings change. Agent stores have no OS backstop, so the lexical gate's decisions are frozen.

## 1. Context — evidence

1. **Precision exceptions are a dead end.** Draft r1 of this spec tried narrow lexical exemptions for `os.path.join(var, 'lit')` and `sed s/k=//`. The Antigravity review (2026-12-08, `run_e7896416b8df`, FAIL, 4 P0) built bypasses for both, the same pattern as SPEC-H40/H43:
   - `os.path.join`: aliasing (`j = os.path.join`), hex escapes stripped by `lex_literal`, f-string arguments, `getattr`, nested joins, APFS case-insensitivity.
   - `sed`: `w` targets containing `/`, `;`-chains, the GNU `e` flag, `perl -pe`.

   The earlier WIP attempt (`f0a5712`, `docs/reports/2026-12-08-spec-h45-review.md`) was worse, and it had been **installed** as the live `~/.local/bin/hkit` until the 2026-12-08 reinstall from `main`.
2. **The real cost is the hint, not the deny.** The coordinator's replay on `main` build `d48141656e91` shows each false positive has an allowed rewrite that a precise hint can teach:

| denied today (false positive) | today's reason / hint | allowed rewrite (replayed: allow) |
|---|---|---|
| `python3 -c "import os; os.path.join(inp, 'a.csv')"` | "inline interpreter referencing a protected Bronze path" / "Read the file with the Read tool…" (`bronze.rs:717`) | `p = inp + '/a.csv'` or `Path(inp) / 'a.csv'` |
| `tempfile` heredoc with `os.path.join(d, 'wal.log')` | "heredoc script body that names a protected Bronze path" / "keep scripts away from protected paths" (`hooks.rs:127-128`) | the same body with `d + '/wal.log'` |
| `… \| sed 's/sha256=//'` | "command 'sed' outside the Bronze read list" / read-list hint (`bronze.rs:450`) | `sed 's\|sha256=\|\|'` |
| `M=<Bronze path>; cat $M/x` (true positive) | "no command head" / `NAV_HINT` "use absolute paths…" (`bronze.rs:607`) | `cat <abs path>` |

   This is AgentsView item A6 ("actionable hints with a suggested command"; 97 hkit blocks).

## 2. Design Gate (deepest-module plan)

1. **Script trigger** (`bronze_script.rs`, 415L). Add `pub fn protected_trigger(lang, script, protected) -> Option<Trigger>` next to `verdict`. `Trigger` is `Literal` (a literal names a protected path) or `Marker(&'static str)` (a `MARKERS` hit). `verdict` stays the single source of decisions: assert `verdict(..) == Verdict::Protected` iff `protected_trigger(..).is_some()` for the same inputs (`Unsure` cases keep today's reason and hint).
2. **Deny sites** (`bronze.rs:714-720`, `hooks.rs:122-130`). When the trigger is `Marker(m)`:
   - reason: `… builds a path with '<m>', which the gate cannot resolve statically`
   - hint: `Write the path as plain concatenation of a variable and a literal (e.g. d + '/a.csv' or Path(d) / 'a.csv'), or move the code to a script file; Bronze paths stay read-only.`

   For `Literal`, the reason says `names a protected Bronze path` and today's hint stays.
3. **Headless assignment** (`bronze.rs:590-609`). New `ASSIGN_HINT`: `Do not store a Bronze path in a shell variable; put the absolute path inline in a read-list command (cat /abs/path, ls /abs/dir).` `cd`/`pushd`/`for` keep `NAV_HINT`.
4. **Root-collapse token** (`read_list_deny`, `bronze.rs:446-451`). When a non-read-head command is denied **only** because a token collapses to the filesystem root through `//` or `=/`, the hint becomes: `A '//' or '=/' token reads as the filesystem root; for sed use another delimiter (s|a|b|).` If that condition cannot be isolated without touching decision code, keep today's hint and say so in the report.
5. **Line caps:** `bronze.rs` is 736L. It must stay `<= 750`; move strings into `bronze_script.rs` if needed.

## 3. Acceptance Criteria

- **AC-1 (decisions frozen).** These pass **unedited**:
  - every `crates/hkit-core/tests/bronze_*.rs` and `crates/hkit-cli/tests/bronze_host*.rs`, except the one intentional remediation assertion at `crates/hkit-core/tests/bronze_parser.rs:93-102`, which flips to `ASSIGN_HINT` (`:62-80` stays on `NAV_HINT`)
  - `bronze_tests.rs`, `shell_policy_tests.rs`, `bronze_script.rs` `mod tests`
  - `harness/tests/test_bronze_replay.py`

  A new property test in `bronze_script.rs` checks `verdict == Protected` iff `protected_trigger.is_some()` over every existing hit/clean row plus 200 `random.Random(42)`-style seeded mutations (a seeded LCG in Rust).
- **AC-2 (script hints).** Tests in `crates/hkit-core/src/bronze_tests.rs`:
  - The §1.2 `os.path.join` command and the `tempfile` heredoc are still denied. Their remediation contains `d + '/a.csv'` and their reason contains `os.path.join`.
  - `python3 -c "open('/Users/shibuka/Projetos/alti/x','w')"` is still denied with reason `names a protected Bronze path`.
- **AC-3 (assignment + root hints).** `M=/Users/shibuka/.claude/projects; cat $M/x` is denied with a remediation containing `shell variable`. `… | sed 's/sha256=//'` is denied with a remediation containing `another delimiter`, or the report explains why §2.4 was kept.
- **AC-4 (replay, coordinator gate).** On the built binary, the coordinator replays every must-deny command from `docs/reports/2026-12-08-spec-h45-review.md` and the SPEC-H46 r1 review. All stay denied, and the four §1.2 rewrites stay allowed. The result goes in §7.

## 4. Non-Goals

- No new allow path; no `MARKERS` change; no change to `protected_paths`, the OS layer or rule ids.
- No precision exemption for `os.path.join` or `sed` (rejected twice by review; see §1.1).

## 5. Tasks (each ≤ ~70 worker calls, ≤ 2 ACs)

| Task | ACs | Touch | Model |
|---|---|---|---|
| T01 | AC-1 (property part), AC-2 | `crates/hkit-core/src/bronze_script.rs`, `crates/hkit-core/src/bronze.rs` (`:714-720` only), `crates/hkit-core/src/hooks.rs` (`:122-130` only), `crates/hkit-core/src/bronze_heredoc.rs` (return the trigger with `body_hit`), `crates/hkit-core/src/bronze_tests.rs` | `nvidia/moonshotai/kimi-k3.1-pro` |
| T02 | AC-1 (frozen part), AC-3 | `crates/hkit-core/src/bronze.rs` (`:18-24`, `:446-451`, `:590-609`), `crates/hkit-core/tests/bronze_parser.rs` (`:93-102` only), new `crates/hkit-core/tests/bronze_h46_hints.rs` | `nvidia/nvidia/nemotron-3-ultra-550b-a55b` |

Both tasks edit `bronze.rs` in disjoint ranges. Run them in parallel on separate worktrees; the coordinator merges T02 first, then T01. No RED commit is required: hint strings carry no frozen test.

## 6. Verification (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q && uv run pytest -q harness/tests/test_bronze_replay.py && cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .`

## 7. Log

- 2026-12-08 r1: precision exemptions for `os.path.join` and `sed` s///. Antigravity review FAIL (4 P0, 2 P1, 1 P2; 9 bypass classes).
- 2026-12-08 AC-4 replay (coordinator, branch `EduardoShibukawa/analisar-estado-agent-harness` after T02 `2102b89` and T01 `169d12e`/`670876a`/`b8c3e1b`). The merged build was compared with the installed `main` build (`d48141656e91`):
  - all 19 bypass commands from `docs/reports/2026-12-08-spec-h45-review.md`: 19 denied, 0 decision differences;
  - the 5 SPEC-H43 r8 dynamic-exec bypasses: denied;
  - the false-positive, must-deny and rewrite probes: identical decisions; the 3 marker false positives now name `os.path.join` and teach `d + '/a.csv'`.
  Gates: fmt, clippy, 681 Rust tests and the Bronze replay pytest pass. The root-collapse (`sed s/k=//`) hint was not done (T02 escape clause).
- 2026-12-08 T01 review: the first worker commit `463dff1` deleted the only `check_dynamic_exec` call (the SPEC-H43 r8 fix, `558d040`, which shipped with no test) and reopened 5 pipe-to-shell/eval bypasses. The coordinator replay caught it. Fixed in `8ebfbf8`, plus a new frozen `crates/hkit-core/tests/bronze_dynamic.rs`.
- 2026-12-08 open gap on `main` (not caused by H46; needs its own Bronze spec): a protected path's **tail** as a literal is not recognized. A python3 -c that writes `home + '/<alti project tail>/x'`, or `Path(home) / '<dir>' / '<project>'`, is allowed when `home` comes from no marker. Agent stores are still denied. The marker hint was reworded so it does not read as a recipe for Bronze paths.
- 2026-12-08 r2: scope cut to hints only; every decision is frozen. Not re-reviewed: the change is string-only, and AC-1 plus the AC-4 replay mechanically prove decision invariance (spec-review-loop cap).
- 2026-12-11: AC-4 frozen as `crates/hkit-core/tests/bronze_must_deny.rs` (T03); all four ACs cited and covered, status `active`.
