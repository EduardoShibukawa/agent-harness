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
judge:
  verdict: null
  family: null
  model: null
  rubric: null
  spec_hash: null
  at: null
  findings: null
pr: null
updated: 2026-12-22
---

# AH-I002-S01 — Every failed verification names the failing check

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

A FAIL without a name cannot be fixed by a worker or a person. Seen several times in the 2026-12-22 dogfood, including a stop gate that answered from a cached verdict (queue item A8).

## Current state (evidence)

- Reproduced on 2026-12-22 with the `BC-1` below on today's binary: `hkit verify` exits 1 and prints `failing checks:` with nothing under it, although the log above names the failing test. A command that fails without output is not named at all.
- `crates/hkit-core/src/output.rs` picks high-signal log lines for the summary; it does not extract test ids. The new parser does only that, and `output.rs` prints its result.
- `crates/hkit-cli/src/end_gate.rs` answers a cached FAIL without naming the test.
- Unreviewed work exists on branch `dogfood/a8-failing-names` (pushed, about 520 added lines in 15 files, no receipt). It is a starting point, not evidence: the worker may reuse it, slice by slice, and it must pass this verifier like new code.

## Scope

In:
- One pure `failing_checks` parser for cargo, pytest, ExUnit, bun, hkit and compiler output.
- Names stored in the receipt as an optional, unhashed field and shown by verify and by the stop gate, cached or not.
- A failing command with unrecognized output is named by its configured command text.
- Each entry is one line of at most 200 characters, at most 100 entries, with secret-looking values masked. Assertion text is never stored.

Out:
- Changing what passes or fails.
- The ratchet baseline (S09).
- Which log lines the summary shows.

## Done when

- [ ] **AC-1** For cargo, pytest, ExUnit, bun, hkit rule lines and compiler errors, sample output copied from a real run, with one failure and one pass, gives a list equal to the failing name alone. There is one test per format.
- [ ] **AC-2** A failing command with unrecognized output is reported by its command text.
- [ ] **AC-3** With a cached FAIL receipt and no `last-fail.log`, the stop gate still names the failing test.
- [ ] **AC-4** A receipt without the new field (older binary) is still accepted, and the field does not change the receipt hash.
- [ ] **AC-5** A planted secret in a failure line does not reach the receipt or the stop message.
- [ ] **BC-1** Boundary check: the built `hkit` binary runs on a temporary repo with one red test, one green test and one silent failing command. It exits 1 and lists the red test and the command, not the green test.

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
for r in cargo pytest exunit bun hkit compiler; do ran_rs hkit-core "failing_names_from_$r"; done
# AC-2
ran_rs hkit-cli failed_command_is_named
# AC-3
ran_rs hkit-cli cached_fail_names_the_test
# AC-4
ran_rs hkit-core receipt_without_failing_checks_is_accepted
# AC-5
ran_rs hkit-core failing_names_mask_secrets
# BC-1: no fake; the binary built from this tree on a real repo
cargo build -q -p hkit-cli
R="$TMPDIR/repo"; mkdir -p "$R/.harness"; git -C "$R" init -q; echo '{}' > "$R/tsconfig.json"
printf '%s\n' 'import { test, expect } from "bun:test";' \
  'test("planted red", () => expect(1).toBe(2));' 'test("planted green", () => {});' > "$R/a.test.ts"
printf '%s\n' 'version: 1' 'project_name: bc' 'verify_commands:' '  typescript: ["bun test", "false"]' \
  > "$R/.harness/config.yaml"
rc=0; target/debug/hkit verify --repo "$R" > "$TMPDIR/out" 2>&1 || rc=$?
test "$rc" -eq 1
sed -n '/^failing checks:/,/^full log:/p' "$TMPDIR/out" > "$TMPDIR/list"
grep -q 'planted red' "$TMPDIR/list"
grep -qw 'false' "$TMPDIR/list"
if grep -q 'planted green' "$TMPDIR/list"; then exit 1; fi
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | the real binary exits 1 and lists the red test and the silent command, not the green test |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- No other SPEC comes first. S09 edits `verify.rs` after this one.
- PR #77 (merged on 2026-12-22) edited `hooks.rs`; slice 1 starts from a `main` that has it.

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
- `crates/hkit-cli/src/baseline_tests.rs` (new receipt field in fixtures)
- `crates/hkit-cli/src/run_tests.rs` (new receipt field in fixtures)
- `crates/hkit-core/src/feature_catalog.json` (generated)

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

- Failure text can hold secrets: only names are kept, bounded and masked (AC-5).
- `verify.rs` has 710 lines (limit 750): the logic stays in `failing_checks.rs` and `verify_stacks.rs`.
- This SPEC depends on no other SPEC. S09 edits `verify.rs` after this one.
- `lib.rs` and `hooks.rs` are shared by every hook; revert the PR to roll back. Receipts with the extra field stay readable.

## Questions for the owner

None. No open question. Reusing the A8 branch is left to the worker, because the verifier judges the result either way. The SPEC still needs the owner's approval.
