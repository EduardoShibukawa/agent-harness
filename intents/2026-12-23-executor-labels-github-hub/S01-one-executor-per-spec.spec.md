---
kind: spec
id: AH-I014-S01
intent: AH-I014
milestone: M1
title: "Each SPEC names one executor, and each agent claims only its own"
state: blocked
exec: claude
priority: 1
depends_on: []
needs_mac: false
draft: S01-one-executor-per-spec.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T13:57:37Z
  spec_hash: 1c8a24d1caee17d3369e972488106c65a59e58599e434ac08f71de5601ed847b
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEEsbGfYLPHqdjERp97Vqr7n
  quote: "Confirmo."
  rule: null
judge:
  verdict: ready_with_caveats
  family: qwen
  model: qwen/qwen4-35b-a3b
  rubric: "RUBRIC v3 §C"
  spec_hash: 1c8a24d1caee17d3369e972488106c65a59e58599e434ac08f71de5601ed847b
  at: 2026-12-24T01:51:55Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51484741240
owner_only: true
pr: https://github.com/EduardoShibukawa/agent-harness/pull/142
updated: 2026-12-24
---

# AH-I014-S01 — Each SPEC names one executor, and each agent claims only its own

## Why

Covers the INTENT's done criteria 2 (one executor per SPEC, checked), 3 (an agent sees only its own
queue) and 4 (one agent wins a claim). Today nothing says which agent takes an approved SPEC.

`owner_only: true`: it adds a required field to the SPEC format that both repos share, and a new script.

## Current state (evidence)

- `scripts/spec_check.ts` `stateRules` checks `owner_only` from `aligned` on, and knows no executor.
- An open PR from `spec/<id>` marks a SPEC as taken (`intents/README.md`, "States"). Two agents that
  start before either PR exists can both begin.
- The five `exec:*` labels of Scope 1 exist since 2026-12-23, and so does `exec:local`; no script
  reads them.
- The repo activity API (`GET /repos/{owner}/{repo}/activity?ref=`) returns the time of each push.

## Scope

In:

1. **Field.** `exec` in the SPEC front matter, one of `duet`, `claude`, `opencode`, `antigravity`,
   `any`. `spec_check.ts` fails an `aligned`, `approved` or `running` SPEC where it is missing,
   unknown or a list. It is outside `spec_hash`, so rerouting keeps the approval. The template and
   every SPEC in those states get the field.
2. **Judge.** `spec_judge.ts` stops with `AH_SPEC_JUDGE_ERROR` and no verdict, before any model
   call, on a SPEC whose `exec` is not one valid value.
3. **Label mirror.** `scripts/exec_queue.ts label --pr <n>` fails unless the PR has exactly one
   executor label and it equals `exec:<value>` of its SPEC.
4. **Queue.** `exec_queue.ts next --agent <name>` prints, in EXECUTOR.md order, the `approved` SPECs
   whose dependencies are `done`, whose state rules pass, that are free or stale, and whose `exec`
   is that agent or `any`. With `pause: true` it prints none.
5. **Claim.** `exec_queue.ts claim <id> --agent <name>` creates `refs/heads/spec/<id>` at the head of
   `main` through the create-ref API, which refuses an existing ref. The loser exits 3 and stops.
   Nothing pushes with force.
6. **Stale.** A claimed SPEC is free again 24 hours after the last push to its branch, unless its
   state on the branch is `blocked`, a check on the head or a Mac job named after it is queued or
   running, or its PR is ready for review. The next agent keeps the branch: `claim` pushes an empty
   takeover commit on the head it read, so a second takeover is refused as not fast-forward.
7. **Docs.** README and EXECUTOR describe the field, the labels, the queue, the claim and the
   24 hours. They record that the label replaces the scheduled executor of AH-I007-S04.

Out:

- Removing or changing any scheduled routine, or the text of AH-I007-S04: a later SPEC that needs
  the owner.
- Starting an agent. Each agent's own session runs `next` and `claim`.
- Relabelling PRs that already use `exec:local`; new PRs use `exec:claude`.
- The approval rule (S02) and the llm-homelab copy of the field on its own SPECs.

## Done when

- [ ] **AC-1** `spec_check.ts` accepts each of the five values and names the rule for a missing, an
      unknown and a two-value `exec`; the judge refuses the same three before calling a model.
- [ ] **AC-2** `label` passes on one matching label and fails on none, two, or a different one.
- [ ] **AC-3** On a fixture queue with every value, `next` returns for each agent its own SPECs and the
      `any` ones and nothing else, and returns nothing with `pause: true`.
- [ ] **AC-4** `next` offers a SPEC again at 24 hours with no push, and not before, nor when it is
      blocked, waiting for a gate, or waiting for review (one fixture each).
- [ ] **AC-5** `bun scripts/spec_check.ts --all` passes on the repo, the template has `exec`, and
      EXECUTOR.md names the queue command.
- [ ] **BC-1** Boundary check on GitHub: two parallel `claim` calls for a throwaway id leave one
      branch, one exit 0 and one exit 3; the same holds for two takeovers of that branch. The
      throwaway branch is deleted afterwards.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I014-S01:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_check.test.ts AC-1 || exit 1
check scripts/spec_judge.test.ts AC-1 || exit 1
check scripts/exec_queue.test.ts AC-2 AC-3 AC-4 || exit 1
# AC-5
bun scripts/spec_check.ts --all || exit 1
grep -q '^exec:' intents/_templates/SPEC.md || exit 1
grep -q 'exec_queue.ts next' intents/EXECUTOR.md || exit 1
# BC-1: creates, races and deletes spec/exec-queue-smoke-<random> on the real repo
bun scripts/exec_queue.ts smoke | grep -q 'AH_EXEC_QUEUE_SMOKE {"claim":\[0,3\],"takeover":\[0,3\],"deleted":true}' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC lines | cloud | a real run, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- First in this INTENT; S02, S03 and S05 use the field or the queue.
- #136 and #137 (AH-I007-S01 and S02) change EXECUTOR.md and the judge workflow; start from a `main`
  that has them, or rebase.
- AH-I007-S04 plans `scripts/spec_queue.ts` for the scheduled executor. This SPEC uses another file
  name and does not edit that SPEC. S04 should not start while its replacement stands.

## Size and risk

- Risk class: **high**.
- 3 slices, the largest about 290 diff lines with tests.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `scripts/spec_judge.ts`
- `scripts/spec_judge.test.ts`
- `scripts/exec_queue.ts`
- `scripts/exec_queue.test.ts`
- `tests/fixtures/exec_queue/`
- `tests/fixtures/intents/` (the field on the fixtures)
- `mise.toml` (the new test file in `spec-check`)
- `intents/README.md`
- `intents/EXECUTOR.md`
- `intents/_templates/SPEC.md`
- `intents/*/S*.spec.md` (front matter line `exec` on aligned, approved and running SPECs)
- `intents/2026-12-23-executor-labels-github-hub/S01-one-executor-per-spec.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| Two agents work on one SPEC | the create-ref API is atomic, and BC-1 races it for real |
| A slow but live agent loses its SPEC | only after 24 hours with no push, and never while blocked, in a gate or in review |
| An agent ignores the queue | the label check on its PR fails, and the approval checks in EXECUTOR.md still apply |

Rollback: revert the PR; the field is ignored and SPECs are picked by hand as today.

## Questions for the owner

None open. This SPEC rests on answers 3, 8 and 9 in the [INTENT](INTENT.md#open-questions).

## Decisions taken by default

Accepted by the owner on 2026-12-23 ([INTENT, Owner decisions](INTENT.md#owner-decisions)).

| Topic | Decision |
|---|---|
| pi | it reads the `opencode` queue; there is no `exec:pi` |
| Waiting for review | the PR is not a draft |
