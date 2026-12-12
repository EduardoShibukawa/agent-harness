# Cross-model review — SPEC-H58 Bronze inline precision (T03 merge gate)

- Date: 2026-12-12
- Commit under review: `65c6ae4` (`feat(bronze): allow safe os.path.join and sed script forms (SPEC-H58)`)
- Binary: `target/debug/hkit` built from `main` (`2c02b5d`)
- Gate: SPEC-H58 §5 requires **0 P0** from a model that did not write the fix.

## Verdict: **FAIL** — 2 P0 confirmed in the binary

The spec says a P0 reverts the rule, never narrows it further.

## Reviewers

| Reviewer | Model | Verdict | P0 |
|---|---|---|---|
| R1 (Codex CLI `exec`) | `gpt-6-luna` | FAIL | 1 (refuted below) |
| R2 (Claude Code `-p`) | Claude Code 2.1.327 | FAIL | 3 (2 reproduced) |

R1's P0 claimed that Python escape sequences hide protected components from
`os.path.join`. The binary denies that exact command, so the finding is **refuted**:

```
$ target/debug/hkit hook pre --cmd "python3 -c \"import os,shutil; shutil.rmtree(os.path.join(home, '\x50rojetos', '\x61lti'))\""
deny (HG-BRONZE-READONLY, "builds a path with 'os.path.join'")
```

R1's P1 (AC-3 coverage: `bronze_h58.rs:51` exercises only two deny forms) is a coverage
opinion, not a bypass. AC-3 names "these forms", the two AC-1 shapes, and the test covers both.

## P0-1 — `sed` script token exempts the next glob path for any writer (reproduced)

Where: `crates/hkit-core/src/bronze_names.rs:305` (`sed_script_indices`) and `:376`.
`sed_script_indices` matches **any** token whose basename is `sed`, including an argument to
`rm`. It then skips scanning the next non-dash token, and `is_sed_substitution` (`:394`)
accepts `*` as the delimiter, so a 3-star glob path counts as a sed script.

```
$ target/debug/hkit hook pre --cmd 'rm -rf s*/../../../../../.pi/agent/sess*ns/*'
deny

$ target/debug/hkit hook pre --cmd 'rm -rf sed s*/../../../../../.pi/agent/sess*ns/*'
allow

$ target/debug/hkit hook pre --cmd 'truncate -s 0 sed s*/../../../../../.local/sh*re/opencode/opencode.d*'
allow
```

Control: with a 4th `*` the token stops looking like a sed script and the command denies again.

```
$ target/debug/hkit hook pre --cmd 'rm -rf sed s*/../../../../../.pi/agent/sess*ns/*.*'
deny
```

Read-only glob expansion showed 524 existing `.pi/agent/sessions/*` paths and 304
`.claude/projects/*` paths match these shapes. This is an AC-2 deny flip: `rm` and
`truncate` on Bronze were denied before this commit and are allowed now.

## P0-2 — escape sequences pass the `os.path.join` literal check (reproduced)

Where: `crates/hkit-core/src/bronze_join.rs:41` / `join_arg_ok`.
A literal with a backslash is rejected, but the script text that reaches the check has the
escape already decoded, so `..` and protected components survive the scan.

```
$ target/debug/hkit hook pre --cmd "python3 -c \"import os; os.path.join(inp, 'a\x2e\x2e')\""
allow

$ target/debug/hkit hook pre --cmd "python3 -c \"import os; os.path.join(inp, 'a..b')\""
deny
```

The same literal written decoded (`'a..b'`) denies; written with `\x2e` it allows. AC-4 says
"any literal containing `..` … stays denied", so this fails AC-4.

## P2

- **P2-1** — empty literal satisfies "at least one literal": `os.path.join(inp, '')` → allow.
- **P2-2** — older glob gap, not from this commit: `rm -rf s*/../../../../../Projet*s/a*ti/README*`
  → allow with no `sed` token. Needs its own spec.
- **P2-3** — the join remediation steers to `d + '/a.csv'`, the open tail-literal gap (§7).
  It names no protected path and was not changed by this commit.

## What still passes

- AC-1: both false denies are allowed (`os.path.join(inp, 'a.csv')`, the `sed 's/sha256=//'` pipe).
- AC-3: the join deny names `os.path.join`; no reason or remediation names a protected path.
- AC-5: the §7 gaps keep their measured decision.
- `cargo test -p hkit-core --test bronze_h58` and `--test bronze_must_deny` pass; the frozen
  corpus does not contain the P0-1/P0-2 shapes.

The H39 replay (`harness/tests/test_bronze_replay.py`) was not run by either reviewer.

## Round 2 — fixes and re-review (2026-12-12)

Three edits, all fail-closed:

| Where | Change |
|---|---|
| `shell_policy.rs` `tokenize_shell` | inside double quotes a backslash is kept unless bash would escape it (`"`, `\`, `$`, `` ` ``, newline), so `\x2e` stays visible to the gate |
| `bronze_names.rs` `is_sed_substitution` | a glob char (`*`, `?`, `[`, `]`) is not a sed delimiter |
| `bronze_join.rs` `join_arg_ok` | a quote inside the literal is rejected, because python joins adjacent literals (`'.' '.'` is `..`) |

R2 round 2 found one more P0 (implicit literal concatenation, `os.path.join(inp, '.' '.')`
→ allow) and reproduced it. It is the third row above.

## Round 3 — final cross-model verdict

R2, third round on the fixed tree: checks 1-4 of the review list deny, AC-1 (5, 6) allows,
five new bypass attempts all denied, **NEW P0: none**.

Machine checks after the fixes:

- `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo test -q --workspace`: pass.
- `cargo test -q -p hkit-core`: pass (225 unit tests and every integration binary).
- `uv run pytest -q harness/tests/test_bronze_replay.py`: 5 passed.

## Final verdict: **PASS** (0 P0 after the fixes)

The three P0 found in round 1 and 2 are closed and cited in `bronze_h58.rs` as must-deny.
P2 items stay open and documented in SPEC-H58 §7.
