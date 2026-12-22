---
kind: spec
id: AH-I002-S09
intent: AH-I002
milestone: A4
title: "The ratchet compares with the merge-base"
state: draft
priority: 2
depends_on: [AH-I002-S01]
needs_mac: false
draft: S09-merge-base-ratchet.draft.md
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

# AH-I002-S09 — The ratchet compares with the merge-base

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

A fresh worktree judged old code as new debt, and another accepted a real regression (queue item A6).

## Current state (evidence)

- `crates/hkit-cli/src/verify.rs` reads `.storage/slop-baseline.json`, which is local to each worktree and not in git.
- Observed: 13 to 16 suppressions flagged as new after merging the real base; a function that grew from 257 to 260 lines passed in one worktree and failed in another.

## Scope

In:
- Compute the reference metrics from the merge-base commit, cached by its sha.
- Fall back to the stored baseline only when no merge-base exists, and say so.

Out:
- Changing thresholds or metrics.
- The H75 test baseline.

## Done when

- [ ] **AC-1** Two worktrees at the same commit give the same decision whatever their local baseline says.
- [ ] **AC-2** A regression against the merge-base fails even when the local baseline already accepted it.
- [ ] **AC-3** Without a merge-base the fallback is explicit in the output.
- [ ] **BC** Boundary check: the real binary on a temporary git repo with two worktrees.

## Verifier

Run from the repo root. Every command must exit 0; a missing test file or zero executed
tests is a failure.

```sh
# AC-1
cargo test -p hkit-cli ratchet_same_decision_across_worktrees 2>&1 | grep -E '^test .*ratchet_same_decision_across_worktrees.* ok$'
# AC-2
cargo test -p hkit-cli ratchet_regression_against_merge_base 2>&1 | grep -E '^test .*ratchet_regression_against_merge_base.* ok$'
# AC-3
cargo test -p hkit-cli ratchet_fallback_is_named 2>&1 | grep -E '^test .*ratchet_fallback_is_named.* ok$'
# Every AC is cited by a test (L1)
for n in 1 2 3; do git grep --untracked -q "AH-I002-S09:AC-$n" -- \
  crates/hkit-cli/src/verify_tests.rs \
  scripts/ratchet_merge_base.test.ts || exit 1; done
# BC
bun test scripts/ratchet_merge_base.test.ts
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | same verdict in both; the planted regression fails |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high (`crates/hkit-cli/`)**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `crates/hkit-cli/src/ratchet_base.rs`
- `crates/hkit-cli/src/verify.rs`
- `crates/hkit-cli/src/main.rs`
- `crates/hkit-cli/src/verify_tests.rs`
- `scripts/ratchet_merge_base.test.ts`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | The verifier runs the named test files and checks that each AC is cited as `AH-I002-S09:AC-n`. |
| L2 parallel runs | Suite commands set their own short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |

## Risks and rollback

- `verify.rs` is near the 750-line limit, so the code goes to a new module.
- Shallow clones have no merge-base: CI must fetch enough history or the fallback is used.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
