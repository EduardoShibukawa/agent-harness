---
kind: spec
id: AH-I002-S05
intent: AH-I002
milestone: A2
title: "Provider health check and automatic fallback"
state: approved
priority: 2
depends_on: [AH-I002-S03, AH-I002-S04]
needs_mac: false
draft: S05-provider-health-fallback.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 94dd23f57adb47ab9768ffac4adf3fedfed03e1bc142ccc0eef128f59c12fb68
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 94dd23f57adb47ab9768ffac4adf3fedfed03e1bc142ccc0eef128f59c12fb68
  at: 2026-12-22T22:08:43.358Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51182370033
pr: null
updated: 2026-12-23
---

# AH-I002-S05 — Provider health check and automatic fallback

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

Free providers failed several times in one night and each run died with them (queue item A4).

## Current state (evidence)

- Runs hit 429, 404 and exhausted quotas; a person switched the model by hand each time.
- There is no fallback in `workshop.goal`; PR #72 only checks the local model on the Mac runner. Today an unknown `--fallback` flag is ignored without a message.
- `OPENAI_API_KEY` wins for every provider in `Cavaco.Secrets.resolve/2`. A switch from OpenRouter to NVIDIA would send the OpenRouter key to NVIDIA and fail.
- A model name without a known prefix goes to OpenRouter: `openai/x` and `openrouter/openai/x` are the same provider, so they are no fallback for each other.
- One model call may take 580 seconds, so a provider that hangs blocks the run for almost ten minutes.

## Scope

In:
- `--fallback <model>`, repeatable: an ordered list given by the caller, used after `--model`. Each entry is used at most once, and the run never goes back to an earlier one.
- With `--fallback`, each model is checked before its first turn: one real request without tools, 20 seconds at most, through a new `Workshop.Agent.probe/2` that passes the limit to curl as `--max-time`. Any answer from the model counts as healthy, an empty one too.
- The run switches when the check or a turn fails with `auth`, `rate_limit`, `transport` or `http` (S03 kinds). `no_answer` does not switch; it keeps the limit of two errors in a row. A switch after a failed turn uses up that turn.
- The next model gets the messages from before the failed turn. File edits of that turn stay in the workdir.
- When no model is left, the run stops with status `error`. While one is left, this replaces the S03 rule that stops on `auth`.
- A key goes only to its own provider: `OPENAI_API_KEY` belongs to the provider of `--model`. For another provider the key comes from the other sources: `Cavaco.Secrets.resolve(provider, api_key: nil)` already skips the environment, and `Workshop.Agent` already takes `:key` and `:base`, so `secrets.ex` does not change. Without a key the entry fails with `auth` and no request.
- Each entry of `metrics.errors` also names its `model`. The run record gets the optional field `switches`: a list of `turn`, `from`, `to` and `kind`. It is absent when `--fallback` is not used.

Out:
- Choosing models by task size (AH-I004-S12).
- Paid models: the list is explicit and has no default.
- Retrying or waiting on a rate limit.

## Done when

- [ ] **AC-1** With the first model failing in turn 2, the run goes on with the second, which receives the messages of turn 1, and completes. This holds for each of the four kinds.
- [ ] **AC-2** With every model down, the run ends as `error` without a turn and names each model and kind. A server on loopback that accepts and never answers is given up at the check's time limit, with the real curl (the test starts that server and passes a short limit to `probe/2`).
- [ ] **AC-3** The record lists each switch. Without `--fallback` there is no check request, no `switches` field, and the S03 rules hold.
- [ ] **AC-4** The key from `OPENAI_API_KEY` never reaches a second provider.
- [ ] **BC-1** Boundary check: a real run in which OpenRouter and NVIDIA both reject an invalid key names both.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S05:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S05:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
# AC-2, AC-4: policy, check and keys. AC-1, AC-3: whole runs
for ac in AC-2 AC-4; do ran "$ac" $O test/workshop/goal/fallback_test.exs; done
for ac in AC-1 AC-3; do ran "$ac" $O test/workshop/goal/fallback_run_test.exs; done
# Runs without --fallback behave as before
(cd $O && mix test --only scenario test/workshop/goal_scenarios_test.exs)
(cd $O && mix test test/workshop/goal_errors_test.exs test/workshop/goal/run_record_test.exs)
# BC-1: real curl, two real providers. The keychain command is a stub that prints an invalid key.
D="$TMPDIR/goal"; mkdir "$D"
rc=0; (cd $O && env -u WORKSHOP_CURL -u OPENAI_API_BASE OPENAI_API_KEY=invalid CAVACO_KEYCHAIN_CMD="echo invalid" \
  mix workshop.goal --workdir "$D" --model openrouter/openai/gpt-4o-mini \
  --fallback nvidia/nvidia/nemotron-3-ultra-550b-a55b --max-turns 3 --goal hi) || rc=$?
test "$rc" -ne 0
jq -e '.status == "error" and [.metrics.errors[] | [.model, .kind, .status]] ==
  [["openrouter/openai/gpt-4o-mini", "auth", 401],
   ["nvidia/nvidia/nemotron-3-ultra-550b-a55b", "auth", 401]]' "$D/.storage/goal.json"
jq -es 'length == 1 and (.[0].switches | length) == 1 and .[0].switches[0].kind == "auth"' \
  "$D/.storage/receipts/goal_runs.jsonl"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | both providers answer 401, both are named, one switch is recorded; no real key is needed |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S03, AH-I002-S04; needs_mac: false; priority: 2.

- S03 and S04 must be `done` first; all three edit `workshop.goal.ex`.

## Size and risk

- Risk class: **critical (edits a file in `schemas/`)**.
- 2 slice(s), the largest about 240 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/goal/fallback.ex`
- `projects/orchestrator/lib/workshop/agent.ex`
- `projects/orchestrator/test/workshop/goal/fallback_test.exs`
- `projects/orchestrator/lib/mix/tasks/workshop.goal.ex`
- `projects/orchestrator/lib/workshop/goal/run_record.ex`
- `schemas/goal_run.schema.json`
- `projects/orchestrator/test/workshop/goal/fallback_run_test.exs`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I002-S05:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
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

- A weaker fallback model can undo progress: the verify command still decides, and the switch is recorded.
- The check costs one small request per model, only with `--fallback`.
- `agent.ex` has 637 lines on `main` (after PRs #79 and #87) and grows in S03: `probe/2` must keep it under 750, or the model call moves to its own module in a separate slice.
- S03 and S04 must be `done` first; all three edit `workshop.goal.ex`.
- Leave out `--fallback` to turn it off.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Not blocking: which fallback list may the executor use? | (a) free models only, in an order you give; (b) free models, then a paid one with a limit; (c) no default list | (c) now: the caller passes the list, and you add a default once S04 has data | (c) | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre" | Scope Out (no default list) |
