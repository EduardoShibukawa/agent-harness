---
kind: spec
id: AH-I003-S01
intent: AH-I003
milestone: B1
title: "Recipes run on real artifacts (H66 T04, T05, T07)"
state: draft
priority: 2
depends_on: []
needs_mac: false
draft: S01-recipe-evidence.draft.md
source: docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S01 — Recipes run on real artifacts (H66 T04, T05, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Better recipes make every later verifier better, so this goes first.

## Current state (evidence)

- SPEC-H66 §3.3 fixes ten artifact kinds with one command each: `api_contract`, `cli`, `ux`, `judge`, `schema`, `docs`, `trace`, `sandbox`, `ci`, `perf`. Nothing runs them together, and no report says which ones pass.
- Each command was run once on 2026-12-22, on the code of `main`. `api_contract`, `cli`, `ux`, `judge`, `schema`, `trace` and `ci` pass.
- `docs` (`hkit verify --layer contract`) fails: SPEC-H79 has no `horizon`. The rule in `crates/hkit-core/src/contract.rs` then also asks for `acs` or `atrs`, and SPEC-H79 has neither. The command runs every stack and takes over 5 minutes; `AcVerifier` stops at 2 minutes by default.
- `sandbox` exits 0 with skipped tests: the macOS-only cases skip on Linux and inside another sandbox. The CI job `sandbox-real` covers macOS.
- `perf` names `hyperfine`, which no workflow installs, and a placeholder instead of a command.
- `Workshop.Verify.AcVerifier` can already run a command and count its tests, but only through `verify/4`. It ignores skipped tests, reads only the first `test result:` line of cargo, and has no count for `mise run ci-gate`.
- The suites that T05 and T07 name already run in CI. The gap is one report that fails by kind, not more tests.

## Scope

In:
- `Workshop.Verify.Recipes`: a fixed table `kind -> {dir, command, timeout}` with the ten kinds of SPEC-H66 §3.3, and `mix workshop.recipes --repo <path> --out <file> [--only <kinds>] [--hkit <path>] [--allow-not-run <kinds>]`. Commands never come from the command line.
- It reuses the run and count code of `AcVerifier` through one new public function. That function also returns the number of skipped tests and adds up all cargo result lines. The results of `verify/4` do not change otherwise.
- The report has `tree_hash` (`AcVerifier.working_tree_hash/1`) and one row per kind: `kind`, `command`, `verdict`, `reason`, `tests_run`, `skipped`, `output_digest`, `tree_hash`.
- `verdict` is `pass`, `fail` or `not_run`. `pass` needs exit 0, at least one test, no skip and the same tree before and after. Exit 0 with a skip is `not_run`, reason `skipped`; a missing tool is `not_run`, reason `no_tool`.
- The task exits 0 only when every row is `pass`, or is `not_run` and named in `--allow-not-run`. A `fail` can never be allowed.
- Two commands get output flags so that they can be counted: `docs` gets `--json`, and `judge` gets `-rA`. `judge` also runs `test_calibrate.py` (T05). `ci` counts the entries of `runs` in `.storage/harness/eval_report.json`, written by the same run.
- `judge` has a fixed list of required cases, at least one each for base-commit config, receipt tamper, offline and risk under-classification. A case that did not pass fails the row by name.
- The frontmatter of SPEC-H79, so that `docs` can pass (Q2).

Out:
- A new runner outside the verifier area (non-goal of H66 T04), new thresholds or providers.
- An hkit `evidence_receipt` per kind, as §3.3 asks: only `hkit verify` writes that receipt. The rows here are bound to the tree but are not receipts, so SPEC-H66 AC-2 stays open on this point.
- A real page (S02) and the DoD gate (S03).

## Done when

- [ ] **AC-1** The table has exactly the ten kinds of SPEC-H66 §3.3. The test reads them from that file, so a kind added or removed there fails it.
- [ ] **AC-2** Zero tests, a non-zero exit, a timeout and a tree that changes during the run each give `fail`; a skipped test and a missing tool give `not_run`. Each case names its kind and reason, and the exit code follows the scope rule.
- [ ] **AC-3** The `judge` row fails by name when one required case is missing or did not pass.
- [ ] **BC** Boundary check: all ten recipes run on this repo with the hkit built from this tree.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I003-S01:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I003-S01:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
T=test/workshop/verify/recipes_test.exs
ran AC-1 $O $T
for c in zero-tests exit-code timeout tree-changed skipped no-tool; do ran "AC-2 $c" $O $T; done
ran AC-3 $O $T
# AcVerifier still behaves as before
(cd $O && mix test test/workshop/verify/ac_verifier_test.exs)
# BC: the real commands, with the hkit of this tree (about 10 minutes)
cargo build -q -p hkit-cli
R=$PWD
(cd $O && mix workshop.recipes --repo "$R" --hkit "$R/target/debug/hkit" \
  --allow-not-run perf,sandbox --out "$TMPDIR/recipes.json")
jq -e '.tree_hash as $h
  | ([.recipes[].kind] | sort) == ["api_contract","ci","cli","docs","judge","perf","sandbox","schema","trace","ux"]
  and all(.recipes[]; .tree_hash == $h)
  and all(.recipes[] | select(.kind != "perf" and .kind != "sandbox"); .verdict == "pass" and .tests_run > 0 and .skipped == 0)
  and all(.recipes[] | select(.kind == "sandbox"); .verdict == "pass" or (.reason == "skipped" and .tests_run > 0))
  and all(.recipes[] | select(.kind == "perf"); .verdict == "not_run" and .reason == "no_tool")' "$TMPDIR/recipes.json"
# without the allowance, a recipe that did not run is not a success
if (cd $O && mix workshop.recipes --repo "$R" --only perf --out "$TMPDIR/perf.json"); then exit 1; fi
jq -e '.recipes[0].reason == "no_tool"' "$TMPDIR/perf.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | eight kinds pass; `perf` is `not_run`; `sandbox` passes or reports its skips |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (`docs/apps/*/specs/**`)**.
- 1 slice(s), the largest about 290 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/verify/recipes.ex`
- `projects/orchestrator/lib/workshop/verify/ac_verifier.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.recipes.ex`
- `projects/orchestrator/test/workshop/verify/recipes_test.exs`
- `docs/apps/hkit/specs/SPEC-H79-docs-by-app-and-task-required.md`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I003-S01:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
| L2 parallel runs | The verifier exports one private, short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |
| L15 judge runs | The judge runs with the hkit stop gate off, in a checkout where it cannot overwrite verdicts or baselines. |

## Risks and rollback

- The `docs` recipe runs every stack, so it needs its own timeout (15 minutes).
- The new SPEC-H79 frontmatter may lead the contract layer to ask for a test that cites its AC. If so, report it to the owner; do not weaken the rule.
- S03 also uses `ac_verifier.ex` and starts after this SPEC.
- Additive change; revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer |
|---|---|---|---|---|
| Q1 | How is the `perf` kind proven? | (a) leave it open here, reported as `not_run`; (b) install `hyperfine` and choose the command to measure | (a): §3.3 names no command, so there is nothing to measure yet. Not blocking. | |
| Q2 | SPEC-H79 has no `horizon` and no AC, so the `docs` recipe fails. Who fixes it? | (a) this SPEC adds `horizon: V2` and one AC, "specs and tasks live under `docs/apps/<app>/`"; (b) the owner writes them first | (a). Blocking: the boundary check needs `docs` to pass. | |
