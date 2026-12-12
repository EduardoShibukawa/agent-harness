# SPEC-H58 adversarial review — 2026-12-11

> **Scope:** read-only review of `docs/specs/SPEC-H58-bronze-inline-precision.md` before its
> tasks open. **Method:** every command below was run through the built binary
> (`target/debug/hkit hook pre --cmd '<command>'`) at `main` @ `4fef9f4` + this branch's
> working tree, with `harness.yaml` `protected_paths` active. No agent, no hook host.
> **Limit:** this is a single-model review. The spec's AC-4 still requires a cross-model
> review of the diff before merge.

## Verdict

**FAIL for drafting as written: 2 P0, 2 P1, 1 P2.** The spec's central premise (five false
denials) is wrong for three of the five commands, and its `sed` rule names the wrong trigger.
Both P0s are cheap to fix in the spec: they shrink the work instead of adding it.

## P0-1 — three of the five "false-denied" commands are already allowed

| Command (from AC-1) | Measured on `main` |
|---|---|
| `node -e "const c = hex.match(/\w\w/g)"` | **allow** |
| `node -e "lum(hex)"` | **allow** |
| `tempfile` + `wal.log` python heredoc | **allow** |
| `python3 -c "import os; os.path.join(inp, 'a.csv')"` | deny (false positive, real) |
| `sig(){ … }; echo "$(sig x)" \| sed 's/sha256=//'` | deny (false positive, real) |

Consequences:

- Design Gate item 2 (JS regex literal lexer) allows nothing new and carries R2
  ("JS regex lexing cannot be complete"). Drop it; no code change is justified.
- Design Gate item 4 (heredoc trigger) likewise has nothing to fix. Drop it.
- AC-1 must be rewritten to the two real cases, and the three already-allowed commands move
  into AC-2 as regression cases, so a future rule cannot start denying them.

## P0-2 — the `sed` deny is not about the delimiter

Measured:

| Command | Result |
|---|---|
| `sed 's/a/b/' notes.txt` | allow |
| `sed 's/x//g'` | allow |
| `sed 's#/a/#/b/#' x.txt` | allow |
| `sed 's/a=b//'` | allow |
| `sed 's/a=//'` | **deny** |
| `sed 's/=//'` | **deny** |
| `echo 'a=b' \| sed 's/a=//'` | **deny** |
| `printf 'sha256=x' \| sed 's/sha256=//'` | **deny** |

The trigger is a `=` immediately followed by a path piece (`//`), which the lexer reads as
`NAME=<path root>`. It is not the substitution delimiter and not the pipe. So rule 3 as
written ("treat a token starting with `s/` as inert when …") is aimed at the wrong shape: it
would allow a wide class of scripts to reach the `sed` write path for no measured gain, and
it does not name the token a task can test first.

The minimal, testable rule is: **inside a single-quoted token that is exactly one sed script
(`s<d>…<d>…<d>` with one delimiter char and no `w`/`W` command, no `$`, `{`, `}` or
backtick), do not scan the body for path pieces**; the target path of the command is still
checked. `s/a=//` then passes, `s/…/w /alti/x` and any protected path argument still deny.

## P1-1 — `sed -i` is already allowed on unprotected paths

`sed -i 's/a/b/' notes.md` and `sed -i "s/a/b/" $PWD/x.md` are allowed on `main`; only a
protected argument denies (`sed -i 's/a/b/' /Users/shibuka/Projetos/alti/x.md` → deny).
The rewritten rule must say that the path argument keeps deciding, so T02 cannot turn the
script exemption into a write allowance.

## P1-2 — AC-5 tail-literal gap is real

`python3 -c "p = d + '/alti/x.csv'"` → allow, and `python3 -c "p = home + '/grouper/x'"` →
allow, while `d + '/x.csv'` → allow and an absolute protected literal → deny. AC-5 stands as
written. The H42 Seatbelt profile is the only backstop for this class, so the gap stays a real
risk outside a shimmed agent.

## P2-1 — two "stay allowed" cases confirmed

`python3 -c "p = base + '/items'"` → allow; `python3 -c "p = d + '/wal.log'"` → allow;
`os.path.join(a, b)` (two identifiers) → deny; `open('/Users/…/alti/x','w')` → deny.

## Required spec changes

1. AC-1: keep only the `os.path.join` and `sed 's/sha256=//'` cases.
2. AC-2: add the three already-allowed commands as must-stay-allowed.
3. Design Gate: drop items 2 and 4; restate item 3 as the `NAME=`/path-piece rule above.
4. Tasks: T00 becomes RED for 2 must-allow + 3 must-stay-allowed + the frozen deny corpus;
   T02 touches `bronze_names.rs` only. T01 keeps `os.path.join`.
5. Keep the cross-model review (T03) as a merge gate; this review does not replace it.
