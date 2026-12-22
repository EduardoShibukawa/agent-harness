---
kind: spec
id: AH-I003-S04
intent: AH-I003
milestone: B2
title: "Metrics computed from real runs (H63 T04, T07)"
state: draft
priority: 2
depends_on: [AH-I003-S03, AH-I002-S04]
needs_mac: false
draft: S04-metrics-from-real-runs.draft.md
source: docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S04 — Metrics computed from real runs (H63 T04, T07)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H63-observability-traces-and-metrics`](../../docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Milestone gates need numbers that come from work we did, not from fixtures.

## Current state (evidence)

- `mix workshop.metrics` reads the event log and the traces. Goal run records and receipts are not inputs, and an unknown option is ignored: `--goal-runs <file>` exits 0 today and changes nothing.
- The dictionary has 29 metrics. The projection computes 8 of them. Two more are fixed to `insufficient_data`, and a catch-all gives the same answer for the rest, without a reason. A reader cannot tell "no source" from "too little data".
- Each record already has `definition_version` and `source_digest`.
- hkit appends each receipt as one JSON line to `.storage/receipts/history.jsonl`, for PASS and for FAIL (run on 2026-12-22). AH-I002-S04 adds one line per goal run to `.storage/receipts/goal_runs.jsonl`.
- SPEC-H63 §4 is the list of authoritative names. `verify_pass_rate` = PASS / runs is there but not in the dictionary. No name there covers a goal run.

## Scope

In:
- `Workshop.Metrics.Sources` reads JSONL files, and the mix task gets `--goal-runs <file>` (may be repeated) and `--receipts <file>`. A named file that cannot be read, and an unknown option, are errors with a non-zero exit.
- Three new metrics:

  | Name | Value | Coverage | Rule |
  |---|---|---|---|
  | `goal_run_success_rate` | runs with status `complete` / all runs | valid lines / all lines | 1.0 |
  | `goal_run_tokens_median` | median of `tokens.total` over runs that have it; numerator and denominator are the number of runs with tokens and of all runs | runs with tokens / all runs, and 0 when a line is invalid | 0.95 |
  | `verify_pass_rate` | receipts with verdict `PASS` / all receipts | valid lines / all lines | 1.0 |

- A `run_id` or a `receipt_hash` that appears twice counts once. A line that is not JSON, or lacks a field the metric needs, is an invalid line. No line at all is coverage 0.
- Each metric record gains `source` (from the dictionary) and `reason`: `null` when there is a value, `no_source` when no input for it was given or it is not computed yet, `below_coverage` when the input is not enough.
- For these three metrics the digest covers the sha256 of the bytes of the input files, and the window goes from the first to the last record, not to "now".
- One row for the two goal-run names in SPEC-H63 §4.2.

Out:
- Thresholds, targets, dashboards and new event types. The coverage rules of the 29 existing metrics do not change.
- `verified_change_rate`: it needs recorded merges (AH-I003-S07) and stays `insufficient_data`.
- CI, risk and docs metrics: they stay `insufficient_data`, now with a reason. Collecting files from several workdirs is AH-I005-S01.

## Done when

- [ ] **AC-1** The same files give the same digest and the same window in two calls; one changed byte changes the digest.
- [ ] **AC-2** Below the coverage rule each of the three metrics is `insufficient_data` with reason `below_coverage`, never 0 or 1. A repeated run or receipt counts once.
- [ ] **AC-3** Every record has a `source`, and every `insufficient_data` has a reason. A metric that is not computed says `no_source`.
- [ ] **AC-4** A missing input file and an unknown option exit non-zero and name the file or the option.
- [ ] **BC** Boundary check: metrics from a real failed goal run and from real hkit receipts.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I003-S04:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I003-S04:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
S=test/workshop/metrics/sources_test.exs
for c in same-input one-byte; do ran "AC-1 $c" $O $S; done
for c in success tokens receipts duplicate; do ran "AC-2 $c" $O $S; done
ran AC-3 $O test/workshop/metrics/projection_test.exs
for c in missing-file unknown-option; do ran "AC-4 $c" $O $S; done
(cd $O && mix test test/workshop/metrics test/workshop/channel/observe_test.exs)

# BC part 1: the record of a real goal run that fails on an invalid key (as in AH-I002-S04)
G="$TMPDIR/goal"; mkdir "$G"
rc=0; (cd $O && env -u WORKSHOP_CURL -u OPENAI_API_BASE OPENAI_API_KEY=invalid \
  mix workshop.goal --workdir "$G" --model openai/gpt-4o-mini --max-turns 1 --goal bc) || rc=$?
test "$rc" -ne 0
F="$G/.storage/receipts/goal_runs.jsonl"
# BC part 2: one PASS and one FAIL receipt from the real hkit
# a small real repo with one passing bun test
R="$TMPDIR/repo"; mkdir -p "$R/.harness"
printf '%s\n' 'import { test, expect } from "bun:test";' 'test("one", () => expect(1).toBe(1));' > "$R/a.test.ts"
echo '{}' > "$R/tsconfig.json"
echo '.storage/' > "$R/.gitignore"
printf '%s\n' 'version: 1' 'project_name: bc' 'verify_commands:' '  typescript: ["bun test"]' > "$R/.harness/config.yaml"
git -C "$R" init -q -b main
git -C "$R" add -A
git -C "$R" -c user.name=bc -c user.email=bc@example.invalid commit -qm init
cargo build -q -p hkit-cli
target/debug/hkit verify --repo "$R" --layer all
echo 'test("two", () => expect(1).toBe(2));' >> "$R/a.test.ts"
if target/debug/hkit verify --repo "$R" --layer all; then exit 1; fi

metrics() { out=$1; (cd $O && mix workshop.metrics --json --db "$TMPDIR/e.db" --trace-dir "$TMPDIR/none" \
  --goal-runs "$F" --receipts "$R/.storage/receipts/history.jsonl") | tail -n 1 > "$TMPDIR/$out"; }
metrics one.json
jq -e 'INDEX(.name) as $m
  | ($m.goal_run_success_rate | .value == 0 and .numerator == 0 and .denominator == 1 and .coverage == 1 and .reason == null)
  and ($m.goal_run_tokens_median | .value == "insufficient_data" and .reason == "below_coverage")
  and ($m.verify_pass_rate | .value == 0.5 and .denominator == 2 and .reason == null)
  and ($m.verified_change_rate | .value == "insufficient_data" and .reason == "no_source")
  and all(.[]; .source != null and ((.value == "insufficient_data") == (.reason != null)))' "$TMPDIR/one.json"
# the same input gives the same records
metrics two.json
P='map(select(.name | test("^goal_run_|^verify_pass_rate$")))'
test "$(jq -cS "$P" "$TMPDIR/one.json")" = "$(jq -cS "$P" "$TMPDIR/two.json")"
# a broken line changes the digest and removes the value
echo '{"broken' >> "$F"
metrics three.json
jq -e --slurpfile a "$TMPDIR/one.json" '(INDEX(.name).goal_run_success_rate) as $n
  | ($a[0] | INDEX(.name).goal_run_success_rate) as $o
  | $n.value == "insufficient_data" and $n.reason == "below_coverage" and $n.source_digest != $o.source_digest' "$TMPDIR/three.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | one failed run counts as 0 of 1, two receipts as 1 of 2, and a broken line removes the value |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **critical (`docs/apps/*/specs/**`)**.
- 2 slice(s), the largest about 230 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/metrics/projection.ex`
- `projects/orchestrator/lib/workshop/metrics/dictionary.ex`
- `projects/orchestrator/test/workshop/metrics/projection_test.exs`
- `projects/orchestrator/test/workshop/channel/observe_test.exs`
- `docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md`
- `projects/orchestrator/lib/workshop/metrics/sources.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.metrics.ex`
- `projects/orchestrator/test/workshop/metrics/sources_test.exs`
- `docs/reference/workshop/mix.md`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I003-S04:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- The boundary check needs the goal record of AH-I002-S04 and a network connection. It uses an invalid key, so it costs nothing.
- `observe_test.exs` expects exactly 29 metrics; it changes to 32.
- `verify_pass_rate` counts every hkit receipt in the file, also from a red step that was planned. It describes the runs; it is not a gate.
- The new fields are additions to the JSON. Revert the PR to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer |
|---|---|---|---|---|
| Q1 | Not blocking: SPEC-H63 §4 lists the authoritative names and has none for goal runs. Are `goal_run_success_rate` and `goal_run_tokens_median` right? | (a) add both to §4.2 in this SPEC; (b) you choose other names | (a): `task_success_rate` counts tasks in the event log, which is a different thing | |
