---
kind: spec
id: AH-I002-S01
intent: AH-I002
milestone: A1
title: "Every failed verification names the failing check"
state: draft
priority: 1
depends_on: []
needs_mac: false
draft: S01-verify-names-failing-check.draft.md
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

# AH-I002-S01 — Every failed verification names the failing check

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

A FAIL without a name cannot be fixed by a worker or a person. Seen several times in the 2026-12-22 dogfood, including a stop gate that answered from a cached verdict (queue item A8).

## Current state (evidence)

- `hkit verify` reported FAIL with an empty `failing checks:` list; the cause was on the first log line (malformed baseline).
- `crates/hkit-cli/src/end_gate.rs` answers a cached FAIL without naming the test.
- Unmerged work exists in a local worktree on branch `dogfood/a8-failing-names` (about 390 changed lines, not pushed on 2026-12-22, no receipt). It is input, not evidence.

## Scope

In:
- One pure `failing_checks` parser for cargo, pytest, ExUnit, bun, hkit and compiler output.
- Names stored in the receipt as an optional, unhashed field and shown by verify and by the stop gate, cached or not.
- A failing command with unrecognized output is still named.

Out:
- Changing what passes or fails.
- The ratchet baseline (S09).

## Done when

- [ ] **AC-1** The parser returns the failing names for each supported runner and never a passing line.
- [ ] **AC-2** A failing command with unrecognized output is reported by name.
- [ ] **AC-3** With a cached FAIL receipt and no fail log, the stop gate still names the failing test.
- [ ] **AC-4** A receipt written by an older binary is still accepted.
- [ ] **BC** Boundary check: the built `hkit` binary runs on a temporary repo with one failing test and prints its name.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
cargo test -p hkit-core failing_checks 2>&1 | grep -E '^test .*failing_checks.* ok$'
# AC-2
cargo test -p hkit-cli failed_command_is_named 2>&1 | grep -E '^test .*failed_command_is_named.* ok$'
# AC-3
cargo test -p hkit-cli cached_fail_names_the_test 2>&1 | grep -E '^test .*cached_fail_names_the_test.* ok$'
# AC-4
cargo test -p hkit-core receipt_without_failing_checks 2>&1 | grep -E '^test .*receipt_without_failing_checks.* ok$'
# Every AC is cited by a test (L1)
for n in 1 2 3 4; do git grep --untracked -q "AH-I002-S01:AC-$n" -- \
  crates/hkit-core/src/hooks_tests.rs \
  crates/hkit-cli/src/end_gate_tests.rs \
  scripts/verify_failing_names.test.ts || exit 1; done
# BC
bun test scripts/verify_failing_names.test.ts
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the real binary exits non-zero and prints the test name |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (touches `crates/hkit-core/` and `schemas/`)**.
- 2 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `crates/hkit-core/src/failing_checks.rs`
- `crates/hkit-core/src/lib.rs`
- `crates/hkit-core/src/hooks_tests.rs`
- `schemas/evidence_receipt.schema.json`
- `crates/hkit-core/src/output.rs`
- `crates/hkit-core/src/hooks.rs`
- `crates/hkit-cli/src/verify.rs`
- `crates/hkit-cli/src/verify_stacks.rs`
- `crates/hkit-cli/src/verify_rules.rs`
- `crates/hkit-cli/src/baseline.rs`
- `crates/hkit-cli/src/end_gate.rs`
- `crates/hkit-cli/src/end_gate_tests.rs`
- `scripts/verify_failing_names.test.ts`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S01:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- Failure text can hold secrets: only test ids are kept, never assertion text.
- `crates/hkit-core/src/lib.rs` and `hooks.rs` are shared by every hook; revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | What happens to the unmerged A8 work? | (a) adopt it after review, split in the two slices; (b) reimplement from this SPEC | (a): the work follows the same plan and only lacks review and a receipt | | |
