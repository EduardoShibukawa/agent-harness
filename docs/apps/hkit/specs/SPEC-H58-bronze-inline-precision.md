---
type: Spec
id: SPEC-H58
title: Bronze Inline Precision Without New Bypasses
description: "Allow the two inline commands that are false-denied on main (os.path.join with a relative literal, and a sed script whose body ends in '=' before '//') and close the known tail-literal and format-assembly gaps, under a frozen must-deny corpus."
rag_index: false
tags: [spec, bronze, precision, safety]
related:
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
  - docs/specs/SPEC-H46-bronze-cause-hints.md
  - docs/reports/2026-12-08-spec-h45-review.md
  - docs/reports/2026-12-08-spec-h51-bronze-review.md
created: 2026-12-11T00:00:00Z
updated: 2026-12-11T00:00:00Z
horizon: V1
adrs: []
status: active
delivery: partial
delivery_note: "T03 cross-model review open"
acs:
  AC-1: "The two commands that are false-denied on `main` are allowed by `evaluate_pre_tool_use`: `python3 -c \"import os; os.path.join(inp, 'a.csv')\"` and `sig(){ printf \"sha256=$1\"; }; echo \"$(sig x)\" | sed 's/sha256=//'` (the trigger is `=` followed by `//`, not the delimiter)."
  AC-2: "No existing deny flips. Every case in `crates/hkit-core/tests/bronze_*.rs`, `bronze_tests.rs`, `shell_policy_tests.rs`, `harness/tests/test_bronze_replay.py` and `crates/hkit-core/tests/bronze_must_deny.rs` keeps its decision. The three cases already allowed on `main` stay allowed: `python3 -c \"p = base + '/items'\"`, `python3 -c \"p = d + '/wal.log'\"`, `node -e \"const c = hex.match(/\\w\\w/g)\"`, the `node -e` `lum(hex)` call and the `tempfile` + `wal.log` heredoc. The replay over the H39 local runs reports 0 new denies and 0 new allows."
  AC-3: "Each deny on these forms names its trigger in `reason` (`os.path.join`, `shell segment naming a protected Bronze path`) and its `remediation` names the safe rewrite. No reason or remediation names a protected path or teaches a Bronze write."
  AC-4: "`os.path.join(a, b)` with two non-literal arguments, any literal containing `..`, `/`, `\\`, `~` or `$`, any literal that equals a protected component, and any script with a protected literal stays denied. The cross-model review of the diff is a merge gate in section 5, not an AC."
  AC-5: "Known gaps stay explicit and fail closed: a protected path tail as a literal (`home + '/<alti project tail>/x'`, `Path(home) / '<dir>' / '<project>'`), `.format()`/`%` assembly, `env -C=/` and `sed s/k=//` are either denied or listed in §7 with the measured decision."
---

# SPEC-H58 — Bronze Inline Precision Without New Bypasses

> **Source:** SPEC-H45 T03 was removed after review (`d481416`), and SPEC-H51 R01 rejected the
> whole Bronze patch (`f0a5712`) with 4 P0 classes and 60 individual bypasses
> (`docs/reports/2026-12-08-spec-h51-bronze-review.md`). This spec replaces both with the
> narrow, reviewed exemptions only.

## 1. Context — what is proven

`main` (`c7dd887`) already allows `base + '/items'`, `d + '/wal.log'` and `x + '/y'`, and
denies `f'/tmp/{x}'` and `os.path.join(a, b)`. The rejected WIP weakens that floor: it removes
`"os.path.join"` from `MARKERS`, adds a JS regex lexer that hides backticks, filters `=` out of
`bronze_names`, and replaces `path_piece` with `targets_protected`/`literal_pair_hits`. Every
one of those changes opens write/delete bypasses on paths with no OS backstop.

The five real false positives are narrow. No exception may be keyed on host, path or session,
and no runtime flag may disable the lexical gate (Bronze stays `safety`, SPEC-H38).

## 2. Design Gate

1. **`os.path.join`:** keep the marker. Allow a call only when every argument is either a bare
   identifier (no `.`, `[`, call) or a quoted literal that is one safe relative component: no
   `/`, `\`, `..`, `~`, `$`, and no component that matches a protected path (`targets_protected`
   false). The script must contain no `..` literal anywhere.
2. **`sed` script body:** a single-quoted argument that is exactly one sed script
   (`s<d>body<d>repl<d>`, one delimiter char, no `w`/`W` command, no `$`, `{`, `}` or backtick)
   is not scanned for path pieces. The measured trigger is `=` followed by `//`
   (`sed 's/a=//'` denies today, `sed 's/a=b//'` allows), so this is the only shape to fix.
   The path argument keeps deciding: `sed -i 's/a/b/' /Users/…/alti/x.md` still denies, and
   `sed -i 's/a/b/' notes.md` stays allowed as on `main`.
3. Deepest modules: `crates/hkit-core/src/bronze_script.rs` (1 `hits` row for the
   `os.path.join` rule) and `bronze_names.rs` (`sed` script token only). `bronze_heredoc.rs`
   is not touched: its two cases are already allowed.

## 3. Non-Goals

- No WIP port: no `MARKERS` removal, no `b'/' | b'='` in `mid_word`, no `targets_protected` or
  `literal_pair_hits` replacement of `path_piece`.
- No OS layer change, no host exception, no hint that names a Bronze path.
- No new crate; `hkit-core` stays Sans-IO and every file stays `<= 750` lines. One new
  submodule (`bronze_join.rs`) was allowed by the coordinator when the helpers would have
  pushed `bronze_script.rs` past the cap.

## 4. Tasks

| ID | ACs | Touch | Depends |
|---|---|---|---|
| T00 | AC-2 | `crates/hkit-core/tests/bronze_h58.rs` (RED only: 2 must-allow + 5 must-stay-allowed + frozen deny corpus) | — |
| T01 | AC-1, AC-3 | `bronze_script.rs` (`os.path.join` only), `bronze_tests.rs` | T00 |
| T02 | AC-1, AC-3 | `bronze_names.rs` (`sed` script token), `bronze_tests.rs` | T00 |
| T03 | AC-4 | read-only adversarial review report | T01, T02 |
| T04 | AC-5 | `bronze_script.rs` (tail literal and assembler gaps), report §7 | T03 |

Each task is `<= 70` worker calls and cites its ACs in tests. T03 must pass before merge; if it
finds any P0, the rule is reverted, never narrowed further.

## 5. Verification (fail closed)

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q
uv run pytest -q harness/tests/test_bronze_replay.py
cargo run -q -p hkit-cli -- verify --diff --ratchet --layer all --repo .
```

AC-2 replay: run the two must-allow, the five must-stay-allowed and every must-deny on the
built binary, compare with `main`'s decisions, and record the counts in §7.

**Merge gate:** the cross-model review of T03 must report 0 P0 bypasses. The 2026-12-11 review
was written by the model that wrote the fix, so it does not count.

## 6. Risks

- **R1:** the `os.path.join` exemption is the same shape that failed twice (H45, H51). It is
  acceptable only with the "bare identifier or one safe component" rule and the frozen corpus.
- **R2:** the `sed` exemption must never reach the target path. `-i` writes, so a protected
  argument still denies (`docs/reports/2026-12-11-spec-h58-review.md`, P1-1).
- **R3:** the tail-literal gap needs a new lexical rule, not a wider allow. If no safe rule
  exists, T04 reports it and the gap stays open.

## 7. Measured decisions (2026-12-11, `target/debug/hkit hook pre --cmd`)

| Form | Decision | Note |
|---|---|---|
| `python3 -c "import os; os.path.join(inp, 'a.csv')"` | **Allow** (was Deny) | T01, cited in `bronze_h58.rs` |
| `echo "$(sig x)" \| sed 's/sha256=//'` | **Allow** (was Deny) | T02, cited in `bronze_h58.rs` |
| `os.path.join(a, b)` | Deny | no literal argument |
| `os.path.join(home, 'Projetos', 'alti', 'x')` | Deny | literal equals a protected component |
| `sed -i 's/a/b/' /Users/…/alti/x.md` | Deny | protected target |
| `home + '/alti/x.csv'`, `home + '/grouper/x'` | **Allow** | open tail-literal gap |
| `'{}/x'.format(d)`, `'%s/x' % d` | **Allow** | open assembler gap |
| `Path(home) / 'alti' / 'x'` | **Allow** | open tail-literal gap |
| `env -C=/ ls` | **Allow** | cwd change only; the writer in the same line is still gated |
| `sed s/k=// x.txt` | **Allow** | same shape as the fixed case |
| `shutil.rmtree(os.path.join(inp, ''))` | **Deny** (was Allow) | T04: an empty join literal is a bare separator, cited in `bronze_h58.rs` |
| `open('{}/alti/x'.format(h), 'w')` | **Allow** | open assembler gap; the T04 rule was reverted (see §8) |

The tail-literal and assembler gaps stay open. T04 tried a lexical rule for them and two
cross-model rounds found five P0 classes in it (name passed as a format argument, `%1s`/`%-s`
holes, `\x61` escapes, `//`/`/./`/`x/../` normalisation, `string.Template`). Per section 4 the
rule was reverted, not narrowed further: only the empty join literal closed.

## 8. Log

- 2026-12-11: drafted from the H45/H51 review corpora and the removed T03 brief
  (`docs/tasks/SPEC-H45/T03.md` @ `1a1fd6e`). No implementation yet. Cross-model review pending.
- 2026-12-11: T00-T02 shipped: `crates/hkit-core/tests/bronze_h58.rs` (3 tests, AC-1/AC-2/AC-4),
  `crates/hkit-core/src/bronze_join.rs` (new module, split for the 750L cap) and
  `bronze_names.rs` (`sed` script token). `bronze_script.rs` 697L, `bronze_names.rs` 716L,
  `bronze_join.rs` 103L. Status stays `draft`: AC-3 and AC-5 have no test citation, and the
  §7 gaps are measured, not closed. T03 cross-model review is the merge gate and is open.
- 2026-12-11: adversarial review (`docs/reports/2026-12-11-spec-h58-review.md`) FAIL with
  2 P0 / 2 P1 / 1 P2. Measured on the built binary: three of the five "false-denied" commands
  (`node regex`, `lum(hex)`, the `tempfile` heredoc) are already allowed, so the JS regex
  lexer and the heredoc rule are dropped; the `sed` deny comes from `=` before `//`, not from
  the delimiter, so Design Gate item 2 is restated.   AC-1 now lists the two real cases and
  AC-2 freezes the five already-allowed ones. The spec stays `draft`; T03 cross-model review
  is still a merge gate.
- 2026-12-11: T00-T02 merged as `65c6ae4` and the spec marked `active`.
- 2026-12-12: T03 cross-model review (`docs/reports/2026-12-12-spec-h58-cross-review.md`):
  **FAIL, 2 P0 reproduced** on `main` @ `2c02b5d`. P0-1: `bronze_names.rs:305` treats any
  `sed`-named token as the command, so `rm -rf sed s*/../../../../../.pi/agent/sess*ns/*`
  allows a Bronze delete that `rm -rf s*/…` denies. P0-2: `join_arg_ok` sees decoded script
  text, so `os.path.join(inp, 'a\x2e\x2e')` allows while `'a..b'` denies. The Codex reviewer's
  escape P0 was refuted by the binary; the Claude reviewer's two P0 were reproduced. Fix both
  rules, add the two shapes as must-deny, then re-review. If no tight fix exists, revert
  `65c6ae4`.
- 2026-12-12: fixes for the review: `tokenize_shell` keeps a double-quoted `\` that bash
  would not escape; `is_sed_substitution` rejects glob delimiters; `join_arg_ok` rejects a
  quote inside the literal (python implicit concatenation, the third P0 found in round 2).
  Round 3 cross-model review: **P0: none**, AC-1 still allows. `cargo test --workspace`,
  `hkit-core` (225 unit tests) and the H39 replay (5 passed) pass.
- 2026-12-13: T04. `join_arg_ok` now rejects an empty literal: `os.path.join(inp, '')` was
  `inp/`, so `shutil.rmtree(os.path.join(inp, ''))` deleted the protected directory itself. That
  shape is a must-deny in `bronze_h58.rs` (AC-4). The same round tried a lexical rule for the
  assembler gap (a hole plus a protected component in a literal, plus `\xHH`/`\uHHHH` decoding in
  the lexer). Cross-model review round 1 found 3 P0 (name passed as a format argument, `%1s`
  holes, `\x61` escapes) and 13 new false denials (URLs, `src/agent/main.py`); round 2 on the
  tightened rule found 5 P0 (`//`, `/./`, `x/../` normalisation; name split across holes; octal,
  `\U`, `\N{}` and JS `\u{}` escapes; `string.Template`) plus new false denials on ordinary
  formatting. Per section 4 the format rule was reverted, not narrowed again, so the assembler
  and tail-literal gaps stay open and listed in §7. Measured on the built binary after the
  revert: `os.path.join(inp, '')` denies, AC-1/AC-2/AC-5 shapes are unchanged, `hkit verify
  --diff --ratchet --layer all` passes and `cargo test --workspace` is green.
