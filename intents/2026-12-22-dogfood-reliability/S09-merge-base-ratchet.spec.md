---
kind: spec
id: AH-I002-S09
intent: AH-I002
milestone: A4
title: "The ratchet compares with the merge-base"
state: approved
priority: 2
depends_on: [AH-I002-S01]
needs_mac: false
draft: S09-merge-base-ratchet.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: bdbff96e63d94e3a2afd4a09964ddd431f86cd2a7083356cab3f2ae61e49e463
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: bdbff96e63d94e3a2afd4a09964ddd431f86cd2a7083356cab3f2ae61e49e463
  at: 2026-12-23T01:32:21.200Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51219195181
pr: null
updated: 2026-12-23
---

# AH-I002-S09 — The ratchet compares with the merge-base

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

A fresh worktree judged old code as new debt, and another accepted a real regression (queue item A6).

## Current state (evidence)

- `check_slop_ratchet` in `crates/hkit-cli/src/verify.rs` reads `.storage/slop-baseline.json`, which is local to each worktree and not in git. When the file is missing, relative metrics have no reference, only the hard caps work, and the file is written from the current tree.
- Run on `main` (4d32b62d) with the boundary check below: one commit that adds a suppression is denied in a worktree whose baseline has 1, and passes in a worktree at the same commit whose baseline has 2. It also passes in a worktree with no baseline.
- The `verify` job in `ci.yml` starts from a fresh checkout without `.storage/`, so by reading, CI has no relative ratchet today.
- Observed: 13 to 16 suppressions flagged as new after merging the real base; a function that grew from 257 to 260 lines passed in one worktree and failed in another.
- `resolve_base_commit` in `verify_rules.rs` already finds a merge-base. `diff_base` calls it for the local setting `branch.<name>.base`, then `main`, then `origin/main`. The first can differ between worktrees and the second can be stale.

## Scope

In:
- The reference metrics come from the merge-base commit of HEAD with `origin/main`, or with `main` when `origin/main` does not exist. `branch.<name>.base` is not used, because it is local and any agent can write it. `diff_base` itself does not change.
- The merge-base tree is written to a temporary folder with `git archive` and measured with the scan roots and packs of the current tree, so both sides have the same scope. A changed scope does not re-ratify anything when a merge-base exists.
- No cache: one measurement of this repo takes about 1 s with a release build (about 6 s with a debug build).
- When a merge-base exists but its tree cannot be read or measured, `--ratchet` fails and names the cause.
- When no merge-base exists, the stored baseline is used as today and the output has the line `ratchet reference: stored baseline (no merge-base)`. Otherwise it has `ratchet reference: merge-base <short sha>`. Both lines are printed on pass and on deny.
- `.storage/slop-baseline.json` is still written as today, because `route`, `curate` and `data-ml` read it.
- The two deny hints in `crates/hkit-core/src/verify.rs` that say to remove the baseline and run twice no longer say so.

Out:
- Changing thresholds, hard caps or metrics.
- The H75 test baseline.
- A new way to accept an intended increase (Q1).

## Done when

- [ ] **AC-1** Two worktrees at the same commit give the same decision and the same reference sha, whatever their local baseline and `branch.<name>.base` say.
- [ ] **AC-2** A regression against the merge-base fails even when the local baseline already accepted it.
- [ ] **AC-3** Without a merge-base the output names the stored baseline as the reference; with one it names the short sha.
- [ ] **AC-4** With a stale local `main`, debt that came in by merging `origin/main` is not counted as new.
- [ ] **AC-5** A change of the scan roots on the branch does not let a regression pass, and old debt in a newly scanned folder is not counted as new.
- [ ] **AC-6** When the merge-base tree cannot be read, `--ratchet` fails instead of using the stored baseline.
- [ ] **AC-7** No ratchet hint tells the user to remove the baseline file.
- [ ] **BC-1** Boundary check: the built `hkit` binary on a temporary git repo with two worktrees. The same new suppression is denied with an honest baseline, with a baseline that already accepts it, and with none.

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
ran_rs hkit-cli ratchet_same_decision_across_worktrees
# AC-2
ran_rs hkit-cli ratchet_regression_against_merge_base
# AC-3
ran_rs hkit-cli ratchet_reference_is_named
# AC-4
ran_rs hkit-cli ratchet_ignores_debt_merged_from_origin_main
# AC-5
ran_rs hkit-cli ratchet_scope_change_keeps_the_reference
# AC-6
ran_rs hkit-cli ratchet_unreadable_base_fails
# AC-7
ran_rs hkit-core ratchet_hints_keep_the_baseline
# BC-1: no fake; the binary built from this tree on a real repo with two worktrees
cargo build -q -p hkit-cli
R="$TMPDIR/repo"; T="$TMPDIR/two"; mkdir -p "$R/.harness" "$R/src"; git -C "$R" init -q -b main
g() { git -C "$R" -c user.name=bc -c user.email=bc@localhost "$@"; }
printf '%s\n' 'version: 1' 'project_name: bc' 'verify_commands:' '  typescript: ["bun test"]' > "$R/.harness/config.yaml"
echo '.storage/' > "$R/.gitignore"; echo '{}' > "$R/tsconfig.json"
printf '%s\n' 'import { test } from "bun:test";' 'test("green", () => {});' > "$R/a.test.ts"
printf '%s\n' '// @ts-expect-error old debt' 'export const a: number = "1";' > "$R/src/a.ts"
g add -A; g commit -qm base
target/debug/hkit verify --ratchet --repo "$R" > "$TMPDIR/base.out" 2>&1   # old debt alone passes
g checkout -qb work
printf '%s\n' '// @ts-expect-error new debt' 'export const b: number = "2";' >> "$R/src/a.ts"
g commit -qam 'one more suppression'
g worktree add -q --detach "$T" work
denied() { rc=0; target/debug/hkit verify --ratchet --repo "$1" > "$TMPDIR/out" 2>&1 || rc=$?
  test "$rc" -eq 1; grep -q 'HG-RATCHET-SUPPRESSIONS.* from 1 to 2' "$TMPDIR/out"; }
B=.storage/slop-baseline.json
denied "$R"                                              # local baseline: 1 suppression
mkdir -p "$T/.storage"; sed 's/"suppression_count": 1/"suppression_count": 2/' "$R/$B" > "$T/$B"
grep -q '"suppression_count": 2' "$T/$B"
denied "$T"                                              # local baseline already accepts the new one
rm "$T/$B"; denied "$T"                                  # no local baseline, as in CI
grep -q 'ratchet reference: merge-base' "$TMPDIR/out"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | old debt passes; the planted suppression is denied in all three states |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S01; needs_mac: false; priority: 2.

- S01 must be `done` first: both edit `verify.rs`.

## Size and risk

- Risk class: **critical (touches `crates/hkit-core/`)**.
- 2 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `crates/hkit-cli/src/ratchet_base.rs`
- `crates/hkit-cli/src/ratchet_base_tests.rs`
- `crates/hkit-cli/src/verify.rs`
- `crates/hkit-cli/src/verify_rules.rs`
- `crates/hkit-cli/src/main.rs`
- `crates/hkit-core/src/verify.rs`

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

- `verify.rs` has 710 lines (limit 750) and `verify_tests.rs` has 907: the logic goes to `ratchet_base.rs` and the tests of AC-1 to AC-6 to `ratchet_base_tests.rs`. The test of AC-7 goes to the test module in `crates/hkit-core/src/verify.rs`.
- CI becomes stricter: a PR that raises a relative metric is red from then on. That is the goal, but see Q1.
- On `main` itself the merge-base is HEAD, so only uncommitted changes are compared.
- A shallow clone may have no merge-base and then uses the stored baseline. The checkouts in `ci.yml` fetch the full history today.
- The existing ratchet tests use folders without git, so they take the fallback path and must stay green unchanged.
- This SPEC comes after S01, which also edits `verify.rs`.
- Revert the PR to roll back; the stored baseline is still there.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | How is an intended increase of a relative metric accepted? Removing the local baseline no longer works. | (a) the owner merges that PR by hand over the red check; (b) a committed exception file that names the metric and the new value, in a later SPEC | (a), not blocking: it needs no new code and keeps the decision with the owner | (a) | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre" | Scope Out (Q1) |

The SPEC still needs the owner's approval.
