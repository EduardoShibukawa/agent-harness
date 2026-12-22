---
kind: spec
id: AH-I003-S03
intent: AH-I003
milestone: B1
title: "Definition of Done checked on a real slice (H66 T08)"
state: draft
priority: 2
depends_on: [AH-I003-S01]
needs_mac: false
draft: S03-dod-gate-real-slice.draft.md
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

# AH-I003-S03 — Definition of Done checked on a real slice (H66 T08)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

`done` must mean recorded evidence, for our own slices too.

## Current state (evidence)

- `Workshop.Verify.DodGate` is a pure check over one map. `mix workshop.gate --evidence <file>` fills that map from one JSON file, `tree_hash` included, so nothing compares the evidence with the real tree.
- `AcVerifier.verify/4` already runs the AC recipes and hkit, and returns a tree id. It was run on a small real repo and passed. Its only caller in `lib` is `workshop.demo`.
- There are two hash families. hkit receipts use a `blake3:` hash; `AcVerifier.working_tree_hash/1` is a `git write-tree` id. They are never equal, and no hkit command prints the first one.
- The gate is not fully fail-closed. An unknown or missing `risk_class` skips the approval check. A missing or malformed `open_escalations` counts as none. A missing `tests_skipped` counts as false.
- `AcVerifier.verify/4` raises `WithClauseError` when a helper returns a 3-tuple error, for example outside a git repo. Its `done` map has no `tests_run`, which the gate requires.
- `hkit risk --diff` answers `low` when the diff is empty, and its default base gives an empty diff on `main`. The base must be explicit.

## Scope

In:
- An evidence directory. Each file has one writer:

  | File | Writer | Content |
  |---|---|---|
  | `slice.json` | orchestrator | `task_id`, `implementer`, `acs` (`id`, `recipe`), `milestone`, `metrics`, `docs_updated` or `docs_reason`, `open_escalations` |
  | `verify.json` | `--collect` only | AC results, hkit receipt, `tests_skipped`, `tree_hash` (write-tree id), `risk_class`, `base` (commit id) |
  | `review.json` | reviewer | `reviewer`, `verdict`, `tree_hash` |
  | `trace.json` | orchestrator | `trace_id`, `span_id` |
  | `approval.json` | owner; only for high or critical | `by`, `tree_hash` |

- `mix workshop.gate --collect --repo <path> --dir <evidence> --base <rev> [--hkit <path>]` runs `AcVerifier.verify` and `hkit risk --diff --json --base <rev>`, then writes `verify.json`. The risk class never comes from `slice.json`. A failed verification, an unknown base or an empty diff exits 1 with the reason and removes an old `verify.json`.
- `mix workshop.gate --dod --repo <path> --dir <evidence>` computes the tree id of `<path>` now and compares it with `verify.json`, `review.json` and `approval.json`. A difference is `receipt_stale`, `review_missing` or `approval_missing`. The gate compares write-tree ids only and prints the `blake3:` receipt hash next to them.
- The output has `verdict`, `reasons`, `milestone`, `metrics`, `risk_class` and `tree_hash`. `milestone` is `MVP`, `V1` or `V2` (SPEC-H66 §6), and every metric name must be in `Workshop.Metrics.Dictionary`.
- Exit codes stay as they are: 0 PASS, 1 FAIL, 2 when the input cannot be used (`slice.json` missing or malformed, unknown milestone or metric, no `--base`).
- An evidence directory inside the repo and not ignored by git exits 2, because writing the evidence would change the tree.
- The three fail-open cases are closed for `--evidence` too, with the existing reasons: `approval_missing`, `open_escalation`, `tests_skipped`.
- `AcVerifier.verify/4` returns `{:error, reason}` for every helper error, and `done` gains `tests_run`.

Out:
- Any merge action, and any change to `crates/`.
- Signed files. Whoever can write the directory can write a review or an approval. Append-only records bound to hashes are AH-I003-S06.

## Done when

- [ ] **AC-1** Each missing or malformed file gives its reason: `verify.json` gives `receipt_missing`, `review.json` gives `review_missing`, `trace.json` gives `trace_missing`, and `approval.json` on a high-risk slice gives `approval_missing`. A missing `slice.json` exits 2.
- [ ] **AC-2** After a change in the tree, the verification is `receipt_stale`, the review is `review_missing` and the approval is `approval_missing`.
- [ ] **AC-3** The output names the milestone and the metrics; an unknown name of either exits 2.
- [ ] **AC-4** An unknown or missing `risk_class`, missing or malformed `open_escalations` and a missing `tests_skipped` each fail, with `--evidence` and with `--dod`.
- [ ] **AC-5** `AcVerifier.verify/4` outside a git repo and with a failing hkit returns `{:error, reason}` and does not raise.
- [ ] **BC** Boundary check: real bun, git and hkit on a small repo: PASS, then one changed line is refused as stale.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I003-S03:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I003-S03:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
T=test/workshop/verify
for c in verify review trace approval slice; do ran "AC-1 $c" $O $T/dod_evidence_test.exs; done
for c in receipt review approval; do ran "AC-2 $c" $O $T/dod_evidence_test.exs; done
for c in output milestone metric; do ran "AC-3 $c" $O $T/dod_evidence_test.exs; done
for c in risk-class escalations tests-skipped; do ran "AC-4 $c" $O $T/dod_gate_test.exs; done
for c in no-git hkit-fail; do ran "AC-5 $c" $O $T/ac_verifier_test.exs; done

# BC
# a small real repo with one passing bun test
R="$TMPDIR/repo"; mkdir -p "$R/.harness"
printf '%s\n' 'import { test, expect } from "bun:test";' 'test("one", () => expect(1).toBe(1));' > "$R/a.test.ts"
echo '{}' > "$R/tsconfig.json"
echo '.storage/' > "$R/.gitignore"
printf '%s\n' 'version: 1' 'project_name: bc' 'verify_commands:' '  typescript: ["bun test"]' > "$R/.harness/config.yaml"
git -C "$R" init -q -b main
git -C "$R" add -A
git -C "$R" -c user.name=bc -c user.email=bc@example.invalid commit -qm init
BASE=$(git -C "$R" rev-parse HEAD)
echo 'test("two", () => expect(2).toBe(2));' >> "$R/a.test.ts"   # the slice
E="$TMPDIR/evidence"; mkdir "$E"
echo '{"task_id":"bc","implementer":"worker-a","acs":[{"id":"AC-1","recipe":"bun test"}],"milestone":"V1","metrics":["task_success_rate"],"docs_reason":"test only","open_escalations":[]}' > "$E/slice.json"
echo '{"trace_id":"4bf92f3577b34da6a3ce929d0e0e4736","span_id":"00f067aa0ba902b7"}' > "$E/trace.json"
cargo build -q -p hkit-cli
H="$PWD/target/debug/hkit"
gate() { (cd $O && mix workshop.gate --repo "$R" --dir "$E" "$@"); }
gate --collect --base "$BASE" --hkit "$H"
jq -e '.risk_class == "low" and .receipt.verdict == "PASS" and .receipt.tests_run == 2' "$E/verify.json"
jq '{reviewer: "reviewer-b", verdict: "pass", tree_hash}' "$E/verify.json" > "$E/review.json"
gate --dod > "$TMPDIR/pass.out"
tail -n 1 "$TMPDIR/pass.out" | jq -e '.verdict == "PASS" and .milestone == "V1" and .metrics == ["task_success_rate"]'
# one changed line: the same evidence is refused
echo '// changed after the verification' >> "$R/a.test.ts"
rc=0; gate --dod > "$TMPDIR/stale.out" || rc=$?
test "$rc" -eq 1
tail -n 1 "$TMPDIR/stale.out" | jq -e '.verdict == "FAIL" and (.reasons | index("receipt_stale") != null)'
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | PASS on the verified tree; `receipt_stale` after one changed line |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 280 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/verify/dod_gate.ex`
- `projects/orchestrator/lib/workshop/verify/ac_verifier.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.gate.ex`
- `projects/orchestrator/test/workshop/verify/dod_gate_test.exs`
- `projects/orchestrator/test/workshop/verify/ac_verifier_test.exs`
- `projects/orchestrator/lib/workshop/verify/dod_evidence.ex`
- `projects/orchestrator/test/workshop/verify/dod_evidence_test.exs`
- `docs/reference/workshop/mix.md`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I003-S03:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- `--evidence` gets stricter: a file without `risk_class`, `open_escalations` or `tests_skipped` failed open before and fails now. No caller in `lib` uses it.
- S01 also changes `ac_verifier.ex`. This SPEC starts after it.
- hkit runs once per `--collect`; on this repo that can take longer than the default limit of 2 minutes in `AcVerifier`. The caller passes the limit.
- Revert the PR to roll back; no stored data changes.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
