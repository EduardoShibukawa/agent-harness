---
kind: spec
id: AH-I007-S08
intent: AH-I007
milestone: P0
title: "The SPEC judge keeps working when a model goes away"
state: running
exec: duet
priority: 1
depends_on: [AH-I007-S01]
needs_mac: false
draft: S08-judge-fallback.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: 1640da1c24a37c14c284a9934d7df62568a6b587cd197be332f2ca77ceb5e97d
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 1640da1c24a37c14c284a9934d7df62568a6b587cd197be332f2ca77ceb5e97d
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: https://github.com/EduardoShibukawa/agent-harness/pull/151
updated: 2026-12-24
---

# AH-I007-S08 — The SPEC judge keeps working when a model goes away

> **Draft.** No question blocks. Nothing here runs until the owner approves this SPEC by id and
> hash.

## Why

From the daily session analysis of 2026-12-22: the judge's pinned model was retired by NVIDIA,
every judge run then failed with "410 Gone", and about 25 SPECs across both repos stopped behind
it. Nothing noticed before a SPEC needed a verdict, nothing switched to another model, and several
sessions tried to fix the judge at the same time. A gate that every SPEC passes through needs a
health check, a second model ready, and one owner.

## Current state (evidence)

- `.github/workflows/spec-judge.yml` pins one model in `JUDGE_MODEL`; `list-models` lists what
  the key can use; `self-test` judges the planted fixture 3 times and the good one once (AH-I006
  BC-1).
- Runs on `main` on 2026-12-22 after 20:00 UTC: the pinned model answered "410 Gone"; a self-test
  with another NVIDIA model did not block the planted SPEC in 3 of 3 runs.
- Several sessions edited and dispatched the judge on the same afternoon; the workflow's
  concurrency group then cancelled queued runs.

## Scope

In:

1. **Primary and fallback in one place.** The `spec_judge` entry of `.github/models.yaml` (S01)
   gains `fallback_model`. The workflow reads both through `model_config.ts get`, never inline.
2. **Fallback on a dead model.** `scripts/spec_judge.ts` retries once with the fallback when the
   primary answers 404 or 410, or names its end of life; any other error is not retried. The
   verdict line says which model judged.
3. **Daily health check.** `spec-judge.yml` gains a daily schedule that runs `self-test` with the
   primary, and with the fallback if the primary fails, and writes one line
   `AH_SPEC_JUDGE_HEALTH {"primary":"pass|fail","fallback":"pass|fail","at":...}`.
4. **Rounds check health first.** Before judging, the executor round (and S04's workflow when it
   exists) reads the newest health line from the last 24 hours. With no passing model it judges
   nothing, keeps the SPECs in their state, and tells the owner once, naming both models.
5. **Picking a new fallback.** When the health line shows a model failing, the judge's owner task
   (below) runs `list-models`, self-tests candidates of a family other than Claude, and opens a PR
   that changes only `models.yaml`; the review round merges it like any PR.
6. **One owner.** `intents/EXECUTOR.md` names the task that owns the judge and states that other
   sessions report a judge problem to the owner task instead of editing or dispatching it. The
   coordinator keeps that task (Duet), and only it dispatches `self-test` or `list-models`.

Out:

- The rubric and the verdict rules (AH-I006).
- A model outside NVIDIA's API (Q6 of S01: NVIDIA only).

## Done when

- [ ] **AC-1** `spec_judge.ts` switches to the fallback on 404, 410 and an end-of-life message, does
      not switch on a timeout or a 5xx, and names the model that judged (fake API).
- [ ] **AC-2** `model_config.ts check` fails when `spec_judge` has no `fallback_model` or when the
      fallback equals the primary.
- [ ] **AC-3** The health-reading step judges nothing and prints one owner message when the newest
      health line is older than 24 hours or both models fail (fixtures).
- [ ] **AC-4** `intents/EXECUTOR.md` names the judge's owner task and the "report, don't edit" rule.
- [ ] **BC-1** Boundary check: one scheduled health run on `main` prints a line with both models
      checked, and at least one passes the self-test (3 of 3 planted blocked).

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S08:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_judge.test.ts AC-1 AC-3 || exit 1
check scripts/model_config.test.ts AC-2 || exit 1
# AC-4
grep -q 'owns the judge' intents/EXECUTOR.md || exit 1
# BC-1: HEALTH_RUN is a scheduled Spec judge run on main, recorded in the PR
gh run view "$HEALTH_RUN" --json event,headBranch -q 'select(.event=="schedule" and .headBranch=="main") | "ok"' | grep -qx ok || exit 1
gh run view "$HEALTH_RUN" --log | grep -qE 'AH_SPEC_JUDGE_HEALTH \{"primary":"(pass|fail)","fallback":"(pass|fail)"' || exit 1
gh run view "$HEALTH_RUN" --log | grep -qE 'AH_SPEC_JUDGE_HEALTH \{[^}]*"pass"' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC line | cloud | a real scheduled run on `main`, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S01; needs_mac: false; priority: 1.

- **S01** gives `.github/models.yaml` and `model_config.ts`.
- **AH-I006** delivery 1 is on `main`; this SPEC changes its script and workflow, not its rules. Its
  self-test must pass with some NVIDIA model before BC-1 can pass; finding that model is the fix
  under way on 2026-12-22, not part of this SPEC.
- The owner task of Scope 6 is a Duet decision: the coordinator named the hourly executor round
  that started at 15:08 local time on 2026-12-22, which is already replacing the retired model.

## Size and risk

- Risk class: **critical** (edits a workflow and the gate every SPEC passes through).
- 3 slices, the largest about 220 diff lines with tests.

Touch files:

- `scripts/spec_judge.ts`
- `scripts/spec_judge.test.ts`
- `scripts/model_config.ts` (one rule)
- `scripts/model_config.test.ts`
- `.github/workflows/spec-judge.yml`
- `.github/models.yaml` (`fallback_model`)
- `intents/EXECUTOR.md` (owner and health paragraphs)
- `intents/2026-12-22-repo-process-automation/S08-judge-fallback.spec.md` (state and closing commit)

## Cost

- One self-test a day: four judge calls on NVIDIA's API, eight when the primary fails.
- Actions minutes: none billed (public repo).

## Risks and rollback

| Risk | What limits it |
|---|---|
| The fallback is weaker and lets a bad SPEC through | it must pass the same self-test (3 of 3 planted blocked) before it is named, and the verdict says which model judged |
| A transient error switches models for no reason | only 404, 410 and end-of-life switch; timeouts and 5xx do not |
| Two sessions fix the judge at once again | one owner task; others report to it |

Rollback: revert the PR; the workflow goes back to one pinned model.

## Questions for the owner

None open.

## Decisions taken by default

Non-blocking, taken as recommended unless the owner says otherwise before approving; a change
edits the text and the hash.

| # | Topic | Decision |
|---|---|---|
| Q22 | Which fallback | the first NVIDIA model of a family other than Claude that passes the self-test, picked by the judge's owner task and named in `models.yaml` through a PR |
| Q23 | Health cadence | once a day, plus before any batch of judge runs |
