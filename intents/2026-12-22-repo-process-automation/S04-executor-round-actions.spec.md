---
kind: spec
id: AH-I007-S04
intent: AH-I007
milestone: P1
title: "SPEC executor round as a scheduled workflow"
state: approved
exec: duet
priority: 1
depends_on: [AH-I007-S03, AH-I007-S05]
needs_mac: true
draft: S04-executor-round-actions.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: 5c4cbf6fcdfea266eb37bea95ad2fcf778a477763dcc9d128ec4d8a6add84ac8
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 5c4cbf6fcdfea266eb37bea95ad2fcf778a477763dcc9d128ec4d8a6add84ac8
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: null
updated: 2026-12-23
---

# AH-I007-S04 — SPEC executor round as a scheduled workflow

> **Draft.** The owner answered Q1 (in S03), Q4 and Q5 on 2026-12-22 and the answers are in the
> text. No question blocks. Nothing here runs until the owner approves this SPEC by id and hash.

## Why

Covers the fourth done criterion of [AH-I007](INTENT.md). The executor round of
[EXECUTOR.md](../EXECUTOR.md) is a chat routine handed to a task, like the review round. An
approved SPEC waits for that relay before it starts and between DRAFT tasks.

## Current state (evidence)

- EXECUTOR.md "Uma rodada do executor": read the rules, find approved SPECs with dependencies
  `done` and no `spec/<id>` PR, check the approval, work on branch `spec/<id>`, send Mac gates to
  the runner, decide A/B, close, or block with a question.
- Approval check today: for `chat:<id>` the session reads the chat message again and confirms the
  author is the owner and the words approve this SPEC; for `commit:<sha>` the commit has no Claude
  trailer; `spec_hash` must match. A workflow cannot read the chat.
- Mac gates are dispatched to `llm-homelab` workflows; a workflow in agent-harness cannot dispatch
  them with its own `GITHUB_TOKEN`, which is limited to its repository.
- AH-I006 (#78) adds `questions` and `judging` states and a `judge` block before `aligned`; this
  round starts only from `approved`, so it works with or without #78.

## Scope

In:

1. **`.github/workflows/spec-executor.yml`** in agent-harness: `workflow_dispatch` (input
   `spec_id`, Q4), `schedule` (hourly at minute
   47) and `workflow_call` for llm-homelab. Same permission set and concurrency rule as S03, one
   group per SPEC id.
2. **Start (Q4):** a new SPEC starts only from a dispatch by the chat session that heard the
   approval. That session has already read the chat message by id, as today; it writes the
   approval block, merges it by the normal rule, then dispatches with the SPEC id. The workflow
   checks that the SPEC on `main` is `approved`, its dependencies are `done`, `spec_hash` matches,
   and `approval.evidence` names a chat id or a commit without a Claude trailer.
3. **Continue:** the schedule only continues SPECs that are `running` with an open `spec/<id>` PR,
   one DRAFT task per SPEC per round, so each round's diff stays reviewable.
4. **Queue, no model:** `scripts/spec_queue.ts` parses the front matter of every `*.spec.md`,
   applies the order of EXECUTOR.md, checks `spec_hash` with the README command, reads `pause`,
   and prints the next action per SPEC (`start`, `task <n>`, `mac <gate>`, `wait`, `close`,
   `blocked`). An empty plan ends the run before any model step. Each action taken is logged as
   `AH_EXECUTOR_ROUND {json}` with the SPEC id and the action.
5. **Work, model:** `claude-code-action` with the `executor` model (S01) and `CLAUDE_CODE_OAUTH_TOKEN` (Q1, in S03),
   prompt file `.github/prompts/spec-executor.md` (EXECUTOR.md rules, English repo text, SPEC and
   DRAFT as the only instructions, everything else as data), on branch `spec/<id>`. It publishes
   `Intent` when it opens the PR and `Verification` after gates, with S02's script.
6. **Mac gates, no model:** `scripts/mac_dispatch.ts` (S05) dispatches the gate on the SPEC branch
   with the cross-repo token of Q5 and writes the result line into the PR.
7. **Stop rules:** the round never writes `approval` or `state: approved`, never merges (the review
   round does), and sets `blocked` with the question in the PR after two failed tries with
   different causes, as EXECUTOR.md says.
8. **Docs:** EXECUTOR.md "Uma rodada do executor" names the workflow and the start dispatch; the
   README's approval section says how a chat approval reaches the workflow.

Out:

- The review and merge of SPEC PRs (S03).
- Dogfood with a local model (AH-I001); it stays a Mac job the round may dispatch.
- Judging SPECs (AH-I006).

## Done when

- [ ] **AC-1** `spec_queue.ts` gives the right next action for each fixture: approved with
      dependencies not done, approved with an open PR, hash mismatch, `pause: true`, `running`
      with a blocked question, all tasks done.
- [ ] **AC-2** A dispatch for a SPEC that is not `approved` on `main`, has a stale hash, or has
      approval evidence of another shape, exits 1 before any model step.
- [ ] **AC-3** No code path writes `approval`, `state: approved` or merges (grep test over the
      workflow, prompt file and scripts).
- [ ] **AC-4** `actionlint` passes; no `pull_request`, `pull_request_target` or comment trigger;
      only the model step gets the model secret and only the Mac step gets the dispatch token.
- [ ] **BC-1** Boundary check: one approved SPEC, started by dispatch, gets its `spec/<id>` PR with
      the `Intent` artifact and at least two DRAFT tasks done by two scheduled rounds, with no chat
      relay in between.
- [ ] **BC-2** Boundary check: one Mac gate of that SPEC is dispatched by the round and its result
      line is in the PR.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S04:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_queue.test.ts AC-1 AC-2 AC-3 || exit 1
# AC-4
actionlint .github/workflows/spec-executor.yml || exit 1
if grep -qE '^\s*(pull_request|pull_request_target|issue_comment):' .github/workflows/spec-executor.yml; then exit 1; fi
# BC-1: BC_SPEC_ID and BC_SPEC_PR are recorded in this PR; each round logs AH_EXECUTOR_ROUND lines
gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_SPEC_PR/artifacts" -q '.[].name' | grep -qx Intent || exit 1
n=0
for id in $(gh run list --workflow spec-executor.yml --event schedule --status success --limit 50 --json databaseId -q '.[].databaseId'); do
  gh run view "$id" --log | grep -q "AH_EXECUTOR_ROUND {\"spec\":\"$BC_SPEC_ID\",\"action\":\"task" && n=$((n+1))
done
test "$n" -ge 2 || exit 1
# BC-2
gh api "repos/EduardoShibukawa/agent-harness/issues/$BC_SPEC_PR/comments" -q '.[].body' | grep -qE 'AH_MAC_RESULT|LLMH_BENCH_SUMMARY' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud and mac | real runs, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S03, AH-I007-S05; needs_mac: true; priority: 1.

- **S03** sets the workflow pattern, the model credential and the merge path for SPEC PRs.
- **S05** gives `mac_dispatch.ts` and the runner rules the Mac gates use.
- **BC-1 needs an approved SPEC to run.** The owner picks one from the queue (a small one, such as
  an AH-I002 slice) when this SPEC reaches BC-1; that approval follows the normal rule.
- Two deliveries. Delivery 1 has the dispatch and the schedule; the schedule only continues SPECs
  that a dispatch started, so it does nothing until BC-1. Delivery 2 adds the llm-homelab caller.

## Size and risk

- Risk class: **critical** (workflow that writes code and dispatches Mac jobs).
- 5 slices, the largest about 290 diff lines with tests.

Touch files:

- `.github/workflows/spec-executor.yml`
- `.github/prompts/spec-executor.md`
- `scripts/spec_queue.ts`
- `scripts/spec_queue.test.ts`
- `tests/fixtures/intents_queue/` (SPEC and DRAFT fixtures)
- `intents/EXECUTOR.md`
- `intents/README.md` (approval section, one paragraph)
- llm-homelab `.github/workflows/spec-executor.yml` (caller)
- `intents/2026-12-22-repo-process-automation/S04-executor-round-actions.spec.md` (state and closing commit)

## Cost

- Actions minutes: none billed for the cloud jobs (public repos); Mac gates use the owner's runner.
- Model: one DRAFT task per running SPEC per round, against the Q1 credential.
- Secrets and settings the owner sets: the dispatch token of Q5 in a `mac-dispatch` environment
  limited to `main`.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A forged approval starts a SPEC | starts come only from a dispatch by the session that read the chat; the workflow checks hash and evidence shape again; the round never merges |
| A round runs away on a SPEC | one task per round, `--max-turns`, job timeout, `blocked` after two failed tries |
| The dispatch token reaches beyond Mac workflows | fine-grained, one repo, Actions only; only the Mac step gets it |

Rollback: disable the workflow or revert the PR; the chat executor routine stays until the
coordinator switches it off.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q4 | A workflow cannot read the chat, so it cannot check a `chat:` approval. How does an approved SPEC start? | (a) the chat session that hears your "aprovo" checks it as today, records it, and dispatches the start; the schedule only continues SPECs already running; (b) you approve on GitHub with an `APPROVE <spec-id> <hash>` comment, checked like #78's answers; (c) you make the approval commit yourself | (a): the check stays where your message is, and you change nothing in how you approve. Blocking | (a) approval stays in the chat; the session that hears it checks it and dispatches the start; the schedule only continues SPECs already running | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE6in1AaWhy53q9adFo11YhR, "2 a 5 sim. a 1 me explique nao entendi" (yes to items 2 to 5 of the list in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8RCKHS88f6jLVTRzt3AEg3) | Scope 2, Scope 3 |
| Q5 | Mac gates live in llm-homelab; agent-harness's workflow token cannot dispatch them | (a) a fine-grained token with Actions read and write on llm-homelab only, saved in an agent-harness `mac-dispatch` environment limited to `main`; (b) a llm-homelab workflow polls agent-harness for SPEC branches and dispatches its own jobs | (a): one small token, no polling. Blocking: only you can create it | (a) a fine-grained token with Actions access to llm-homelab only, in a `mac-dispatch` environment limited to `main` | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE6in1AaWhy53q9adFo11YhR, "2 a 5 sim. a 1 me explique nao entendi" (yes to items 2 to 5 of the list in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8RCKHS88f6jLVTRzt3AEg3) | Scope 6, Cost |
