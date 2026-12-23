---
kind: spec
id: AH-I002-S04
intent: AH-I002
milestone: A2
title: "One record per goal run"
state: approved
priority: 2
depends_on: [AH-I002-S03]
needs_mac: false
draft: S04-per-run-record.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: d59cfee26008df27b5a9d0535a7063c86de5c40446c172e1dc3df802b851d4c0
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: d59cfee26008df27b5a9d0535a7063c86de5c40446c172e1dc3df802b851d4c0
  at: 2026-12-22T22:07:15.006Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51182150792
pr: null
updated: 2026-12-23
---

# AH-I002-S04 — One record per goal run

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Self-improvement reports zero runs because nothing records them (queue item D10; first input of AH-I005).

## Current state (evidence)

- `mise run self-improve-once` reads `.storage/harness/runs/<run_id>/` (`verdict.json`, `trace.otlp.json`) and finds nothing.
- `goal.json` holds measured tokens since PR #72, but the next run overwrites it.
- On `--resume`, `workshop.goal.ex` starts from the saved metrics, so tokens, turn times and errors in `goal.json` cover all runs so far, not the last one.
- A turn without token usage is stored as 0, so "not reported" and "zero" look the same.
- Checked on 2026-12-22 on `main`: a run with an invalid key and one turn ends as `incomplete`, because the loop needs two errors in a row to end as `error`. S03 makes an `auth` error stop at once with `error`; the boundary check below relies on that.

## Scope

In:
- When a run ends as `complete`, `incomplete` or `error`, append one JSON line, in a single write, to `<workdir>/.storage/receipts/goal_runs.jsonl`. A resumed goal is a new run with its own line. The `incomplete` and `error` paths end in `Mix.raise`, so the line is written before it.
- The line has exactly these fields, and `schemas/goal_run.schema.json` allows no other:

  | Field | Value |
  |---|---|
  | `schema_version` | `goal_run/1` |
  | `run_id` | unique per run |
  | `resumed` | true or false |
  | `started_at`, `ended_at` | UTC, ISO 8601 |
  | `goal_sha256` | hash of the goal text |
  | `verify_sha256` | hash of the verify command, or `null` without one |
  | `model`, `provider` | the `--model` value, and the provider that `Cavaco.Secrets` picks for it |
  | `status` | `complete`, `incomplete` or `error` |
  | `turns`, `turn_ms`, `verify_exits` | count, list and list, for this run only |
  | `tokens` | `prompt`, `completion` and `total` for this run only; `null` when the provider reported none |
  | `error_kinds` | list of the S03 kinds, in order, for this run only |
  | `head_sha` | HEAD of the workdir at the end, or `null` when it is not a git repo |

- A record that cannot be written prints a warning with the reason on stderr. It does not change the result or the exit code of the goal.

Out:
- Goal text, verify command text, error text, prompts or model output in the record.
- A record for a process that is killed or crashes: it never reaches an end status.
- Collecting records from several workdirs and the self-improvement reader (AH-I005-S01), and the `worker_result` of the Mac runner (AH-I001-S01).

## Done when

- [ ] **AC-1** A complete, an incomplete and an error run in the same workdir leave three lines with three run ids and the right status. Each line has exactly the fields of the table. The test calls `Mix.Tasks.Workshop.Goal.run/1`, not the writer.
- [ ] **AC-2** A resumed run adds a line with only its own turns, tokens and errors. A run without token usage has `tokens: null`.
- [ ] **AC-3** A key-shaped string planted in the goal, in the verify command and in the provider error is nowhere in the file, and neither is the goal text.
- [ ] **AC-4** When `goal_runs.jsonl` is a directory, a complete run still succeeds and the warning is on stderr.
- [ ] **BC-1** Boundary check: a real run with an invalid key leaves one record that the schema accepts.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S04:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S04:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
R=test/workshop/goal/run_record_test.exs
for ac in AC-1 AC-2 AC-3 AC-4; do ran "$ac" $O $R; done
# The goal loop still behaves as before
(cd $O && mix test --only scenario test/workshop/goal_scenarios_test.exs)
(cd $O && mix test test/workshop/goal_test.exs test/workshop/goal_errors_test.exs)
# BC-1: real curl, real provider, invalid key. The status is `error` because S03 stops on auth.
D="$TMPDIR/goal"; mkdir "$D"
rc=0; (cd $O && env -u WORKSHOP_CURL -u OPENAI_API_BASE OPENAI_API_KEY=invalid \
  mix workshop.goal --workdir "$D" --model openai/gpt-4o-mini --max-turns 1 --goal bc-goal-text) || rc=$?
test "$rc" -ne 0
F="$D/.storage/receipts/goal_runs.jsonl"
jq -es 'length == 1 and .[0].status == "error" and .[0].error_kinds == ["auth"]
  and .[0].turns == 1 and .[0].tokens == null and .[0].provider == "openrouter"' "$F"
if grep -q bc-goal-text "$F"; then exit 1; fi
uv run --project data-ml python -c 'import json, sys, jsonschema
schema = json.load(open("schemas/goal_run.schema.json"))
assert schema["additionalProperties"] is False and len(schema["required"]) == len(schema["properties"])
for line in open(sys.argv[1]): jsonschema.Draft202012Validator(schema).validate(json.loads(line))' "$F"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | one line, status `error`, kind `auth`, accepted by the schema; no real key is needed |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S03; needs_mac: false; priority: 2.

- S03 must be `done` first: the error kinds and the stop on `auth` come from it.
- S05 starts after this SPEC.

## Size and risk

- Risk class: **critical (new file in `schemas/`)**.
- 1 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/goal/run_record.ex`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `schemas/goal_run.schema.json`
- `projects/orchestrator/test/workshop/goal/run_record_test.exs`
- `AGENTS.md`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I002-S04:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- The record is written after `goal.json`, so a failed write never loses the goal state (AC-4).
- Records stay in the workdir. A deleted worktree loses its records until AH-I005-S01 collects them.
- `AGENTS.md` changes only in the number of schema files; it stays within 80 lines.
- S03 must be `done` first: error kinds and the stop on `auth` come from it.
- Revert removes the writer; old records stay readable.

## Questions for the owner

None. No open question. The SPEC still needs the owner's approval.
