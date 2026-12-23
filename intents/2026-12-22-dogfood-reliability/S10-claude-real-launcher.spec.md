---
kind: spec
id: AH-I002-S10
intent: AH-I002
milestone: A4
title: "`install-user` keeps the newest Claude version"
state: approved
priority: 3
depends_on: [AH-I002-S02]
needs_mac: false
draft: S10-claude-real-launcher.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 200925e054dc535d9638d17e49ac0a65011f5fbd224307f807bf9f0819030e41
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 200925e054dc535d9638d17e49ac0a65011f5fbd224307f807bf9f0819030e41
  at: 2026-12-23T01:34:03.622Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51219329936
pr: null
updated: 2026-12-23
---

# AH-I002-S10 — `install-user` keeps the newest Claude version

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

After an install, `claude` started one frozen version and updates never took effect (queue item A9).

## Current state (evidence)

- `install_agent_shim` in `crates/hkit-cli/src/agent_shim.rs` renames the existing `claude` to `claude.real`. When `claude` is a symlink to one file in the versions folder (`<home>/.local/share/claude/versions/<n.n.n>`), `claude.real` stays a symlink to that version.
- `check_shim_integrity` returns `ok` for such a symlink, and `adapter_warnings` in `user_adapters.rs` prints only `overwritten` and `broken`, so `doctor` says nothing.
- Run on `main` (4d32b62d): with versions 2.1.9 and 2.1.10 present and `claude` linked to 2.1.9, `claude.real` starts 2.1.9 after `install-user`. The boundary check below stops at that line today.
- The owner's machine was fixed by hand with a small launcher script; a reinstall must not undo that.

## Scope

In:
- `install-user` replaces `claude.real` with a launcher when it is a symlink to a file in a folder `claude/versions`. This holds for a first install and for an install made by an older `hkit` (shim present, `claude.real` still a symlink), also when the link target no longer exists.
- The launcher is a `sh` script. At each start it takes the highest version in that folder and execs it with all arguments. Only executable files named `n.n.n` count, compared as numbers (2.1.10 is newer than 2.1.9). With no such file it prints the folder on stderr and exits 127.
- Any `claude.real` that is not such a symlink stays untouched: a launcher, a hand-made script or a real binary.
- `doctor` gives the status `pinned` to such a symlink, live or dangling, and warns with a line that starts `shim claude: pinned` and names `hkit install-user` as the fix.

Out:
- Other agents.
- Installing, updating or removing Claude versions.
- The refusal when `claude` is not our shim and `claude.real` exists (Q1).

## Done when

- [ ] **AC-1** After an install over a versioned symlink, `claude.real` starts the highest version by number, and a version added later starts without a reinstall. Files that are not executable or not named `n.n.n` are ignored.
- [ ] **AC-2** A second install leaves the launcher byte for byte the same, and an install over our shim plus a hand-made `claude.real` script succeeds and leaves that script byte for byte the same.
- [ ] **AC-3** `doctor` reports `pinned` and warns for a `claude.real` symlink into the versions folder; for a launcher it reports `ok` and does not warn.
- [ ] **AC-4** With no version in the folder, the launcher exits 127 and names the folder on stderr.
- [ ] **AC-5** An install over an older install (our shim plus a versioned symlink) succeeds, writes the launcher and prints the old link target. The test covers a live and a dangling link, each in its own HOME.
- [ ] **BC-1** Boundary check: the built `hkit` binary installs in a temporary HOME with fake versions 2.1.9 and 2.1.10. `claude.real` starts 2.1.10, then 2.1.11 once it is added. `doctor` names a frozen symlink, and a new install repairs it.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran_rs <crate> <test name>: cargo exits 0, and exactly one test with this name ran and passed
ran_rs() { cargo test -p "$1" "$2" 2>&1 | tee "$TMPDIR/$2.log"
  test "$(grep -Ec "^test ([a-z_0-9]+::)*$2 \.\.\. ok$" "$TMPDIR/$2.log")" -eq 1; }

# AC-1
ran_rs hkit-cli claude_real_starts_newest
# AC-2
ran_rs hkit-cli claude_real_launcher_is_kept
# AC-3
ran_rs hkit-cli doctor_reports_pinned_claude_real
# AC-4
ran_rs hkit-cli claude_launcher_without_versions_fails
# AC-5
ran_rs hkit-cli old_install_gets_the_launcher
# BC-1: no fake installer; the built binary installs into a temporary HOME
cargo build -q -p hkit-cli
H="$TMPDIR/home"; B="$H/.local/bin"; V="$H/.local/share/claude/versions"; mkdir -p "$V" "$B" "$TMPDIR/brew"
fake() { printf '#!/bin/sh\necho "fake-claude %s $*"\n' "$1" > "$V/$1"; chmod +x "$V/$1"; }
hk() { env HOME="$H" HKIT_BREW_BIN_DIR="$TMPDIR/brew" target/debug/hkit "$@"; }
starts() { test "$(HOME="$H" "$B/claude.real" 'a b')" = "fake-claude $1 a b"; }
fake 2.1.9; fake 2.1.10; ln -s "$V/2.1.9" "$B/claude"
hk install-user > "$TMPDIR/install.log" 2>&1
starts 2.1.10                                            # numeric order, not text order
fake 2.1.11; starts 2.1.11                               # no reinstall
cp "$B/claude.real" "$TMPDIR/before"
hk install-user > "$TMPDIR/install2.log" 2>&1
cmp "$TMPDIR/before" "$B/claude.real"
rm "$B/claude.real"; ln -s "$V/2.1.9" "$B/claude.real"   # the frozen state of an old install
hk doctor --repo . > "$TMPDIR/doctor.log" 2>&1 || true   # other findings may set the exit code
grep -q 'WARN \[doctor\] shim claude: pinned' "$TMPDIR/doctor.log"
hk install-user > "$TMPDIR/install3.log" 2>&1
starts 2.1.11
hk doctor --repo . > "$TMPDIR/doctor2.log" 2>&1 || true
grep -Eq '"claude": *"ok"' "$TMPDIR/doctor2.log"         # doctor ran and sees the shim
if grep -q 'shim claude: pinned' "$TMPDIR/doctor2.log"; then exit 1; fi
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | the newest fake version answers after each step; only the temporary HOME and brew folder are written |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S02; needs_mac: false; priority: 3.

- S02 must be `done` first, so the new tests are isolated.

## Size and risk

- Risk class: **high (`crates/hkit-cli/`)**.
- 1 slice(s), about 240 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `crates/hkit-cli/src/agent_shim_launcher.rs` (new; declared inside `agent_shim.rs` with `#[path]`, so `main.rs` does not change)
- `crates/hkit-cli/src/agent_shim.rs`
- `crates/hkit-cli/src/agent_shim_tests.rs`
- `crates/hkit-cli/src/user_adapters.rs`
- `crates/hkit-cli/src/user_adapters_tests.rs`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a named Rust test, and the verifier proves that this exact test ran and passed. A name in a comment, a skipped test or zero matches does not count. |
| L2 parallel runs | The verifier exports one private, short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC-1` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |
| L15 judge runs | The judge runs with the hkit stop gate off, in a checkout where it cannot overwrite verdicts or baselines. |

## Risks and rollback

- A broken launcher stops the owner's CLI. Tests and the boundary check use only a temporary HOME and set `HKIT_BREW_BIN_DIR`, so no real shim is touched.
- Only a symlink is replaced, never a version file. `install-user` prints the old target; to roll back, revert the PR and link `claude.real` to that file again.
- `Path::exists` is false for a dangling symlink: check the link itself (`symlink_metadata`, `read_link`).
- A half-downloaded version could be picked if it is already executable and has a final name. Accepted: the old shim has no better rule.
- The launcher must work with macOS and Linux `sh`; do not use `sort -V`.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | When Claude's updater puts its own `claude` symlink over our shim, `install-user` refuses because `claude.real` exists. Fix it here? | (a) No, separate SPEC: today it fails closed and `doctor` already reports `overwritten`; (b) yes, replace `claude` when it is only a symlink into the versions folder | (a), not blocking | (a) | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre" | Scope Out (Q1) |

The SPEC still needs the owner's approval.
