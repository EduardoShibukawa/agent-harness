---
kind: spec
id: AH-I002-S10
intent: AH-I002
milestone: A4
title: "`install-user` keeps the newest Claude version"
state: draft
priority: 3
depends_on: [AH-I002-S02]
needs_mac: false
draft: S10-claude-real-launcher.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I002-S10 — `install-user` keeps the newest Claude version

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

After install, the shim pointed at one frozen version and updates never took effect (queue item A9).

## Current state (evidence)

- `crates/hkit-cli/src/agent_shim.rs` renames the existing `claude` to `claude.real`; when that is a symlink to one version, it stays there.
- The owner's machine was fixed by hand; a reinstall must not undo that.

## Scope

In:
- When `claude.real` is a symlink into the versions folder, write a launcher that starts the newest version.
- Leave an existing launcher untouched; `doctor` warns about a stale symlink.

Out:
- Other agents.
- Installing or updating Claude itself.

## Done when

- [ ] **AC-1** After install over a versioned symlink, a newer version is started without a reinstall.
- [ ] **AC-2** A second install leaves the launcher byte for byte the same.
- [ ] **AC-3** `doctor` reports a stale symlink by name.
- [ ] **BC** Boundary check: the real binary installs in a temporary HOME with two fake versions.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
cargo test -p hkit-cli claude_real_starts_newest 2>&1 | grep -E '^test .*claude_real_starts_newest.* ok$'
# AC-2
cargo test -p hkit-cli claude_real_launcher_is_kept 2>&1 | grep -E '^test .*claude_real_launcher_is_kept.* ok$'
# AC-3
cargo test -p hkit-cli doctor_reports_stale_claude_real 2>&1 | grep -E '^test .*doctor_reports_stale_claude_real.* ok$'
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S10:AC-$n" -- \
  crates/hkit-cli/src/agent_shim_tests.rs \
  scripts/install_user_claude.test.ts || exit 1; done
# BC
bun test scripts/install_user_claude.test.ts
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the newest fake version answers; the real HOME is untouched |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high (`crates/hkit-cli/`)**.
- 1 slice(s), the largest about 240 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `crates/hkit-cli/src/agent_shim_launcher.rs`
- `crates/hkit-cli/src/agent_shim.rs`
- `crates/hkit-cli/src/agent_shim_tests.rs`
- `scripts/install_user_claude.test.ts`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S10:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- A broken launcher stops the owner's CLI: tests use only a temporary HOME, and the installer keeps a backup.
- Restore the backup to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
