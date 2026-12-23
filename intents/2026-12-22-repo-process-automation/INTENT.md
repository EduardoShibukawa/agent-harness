---
kind: intent
id: AH-I007
title: "Repo process automation: rounds run inside GitHub, the Mac only through runners"
state: active
priority: 1
requested_at: 2026-12-22
source: "owner request of 2026-12-22 in the chat (relayed by the coordinator), drafted by Claude for the owner to confirm"
milestones:
  - id: P0
    title: "Foundations: one model config, review artifacts from a script, a judge that keeps working"
    specs: [AH-I007-S01, AH-I007-S02, AH-I007-S08, AH-I007-S09]
  - id: P1
    title: "Review, merge and the SPEC executor run as GitHub Actions workflows"
    specs: [AH-I007-S03, AH-I007-S04]
  - id: P2
    title: "Mac work only through the self-hosted runners"
    specs: [AH-I007-S05]
  - id: P3
    title: "Local orchestration that keeps context small, and what each PR costs"
    specs: [AH-I007-S06, AH-I007-S07]
updated: 2026-12-23
---

# AH-I007 — Repo process automation

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> **Every SPEC here is a draft; only the owner approves a SPEC.** This INTENT is shared with
> `llm-homelab`: several SPECs deliver one PR in each repo (see "Two repos" below).

## Goal

In the owner's words (2026-12-22): "vamos fazer essas melhorias, e também sugerir melhorias
para nossos agendados, melhorias relacioandos ao processo do repo, devem passar pelo processo de
intent, e podem ser incluidas como parte do processo do proprio repo. Dividindo assim temos 2
layers: - Duet - Repo".

The rounds that keep both repos moving (review and merge, the SPEC executor, Mac jobs) live in
the repos as workflows and scripts, and run without a chat session relaying a trigger. The chat
layer reads their results and talks to the owner.

## For whom

The owner, who should hear about results and questions, not about relays that failed; the chat
coordinator, which today relays every round; and any agent that reads the repo to learn how
work moves.

## Two layers

| Layer | Owns | Changes go through |
|---|---|---|
| Duet (chat) | talking to the owner, chat routines, Slack mirror, the 18:47 summary, approvals heard in the chat | the coordinator, directly |
| Repo | review and merge rounds, the SPEC executor, Mac jobs, model config, PR artifacts | this INTENT, its SPECs and the owner's approval |

This INTENT covers only the Repo layer. When a SPEC here lands, the matching chat routine can be
switched off by the coordinator; that switch is Duet work and is not a done criterion here.

## Context

- Chat routines cannot reach GitHub. Each hourly round posts a "Gatilho" line and the
  coordinator hands it to a task that can. Auto mode blocked that hand-off twice on 2026-12-22.
- Mac work today goes through `workflow_dispatch` on the `llmh-gpu` runner
  (`agent-harness (Mac)`, `engine (Mac GPU)`, `llmh bench (Mac GPU)` in `llm-homelab`) and,
  sometimes, by typing into local Orca terminals; one typed command stayed queued without
  confirmation on 2026-12-22. A light runner (`mac-light`) is proposed in agent-harness #81 and
  llm-homelab #23 and is not installed yet.
- Model endpoints are written into each workflow. `Workshop live (OpenAI)` called the OpenAI API
  with a key that is NVIDIA's (fixed in #80), and the SPEC judge of AH-I006 (#78, llm-homelab
  #24) was planned on OpenAI. The owner decided on 2026-12-22 that CI uses NVIDIA's API, not
  OpenAI, the judge included (Q6).
- SPEC-H80 (#74, approved) defines the `Review` and `Fixes and decisions` PR artifacts. They are
  published by hand today; on 2026-12-22 PRs merged without them and a one-off script back-filled
  28 PRs. Its §9 says no workflow gets `pull-requests: write`, which S03 needs (Q3 below).
- Both repos are public, so GitHub-hosted Actions minutes on standard runners cost nothing.
  `main` in agent-harness is protected with five required checks; admins are not enforced.

## Done when

- [ ] Every model call made by a workflow in either repo takes its endpoint, model and secret name
      from the repo's one model config, and a CI check fails on a hard-coded one (S01).
- [ ] The review publishes `Review` and `Fixes and decisions` pinned to the reviewed SHA on every
      PR it reviews, from a script in the repo, in the chat and in Actions alike (S02).
- [ ] For 7 days in a row, every review and merge in both repos came from the scheduled
      `Review round` workflow, with no chat relay, and every merged PR has the rubric comment and
      the `Review` artifact on its merged SHA (S03).
- [ ] An approved SPEC starts within one hour of its start dispatch and moves one DRAFT task per
      round with no chat relay, until its PR is ready for the review round (S04).
- [ ] For 7 days in a row, every job on the owner's Mac came from a `workflow_dispatch` run, and
      the process docs name no other way to run work there (S05).
- [ ] Local orchestration costs at least 40% fewer input tokens per completed DRAFT task than the
      single long session it replaces, without fewer tasks done, and a measured comparison of
      Duet and local execution says where SPECs should run (S06).
- [ ] The SPEC judge has a daily health check and a tested fallback model, so a retired model
      does not stop the SPEC queue (S08).
- [ ] A SPEC that passes the judge is approved automatically, as the owner asked on 2026-12-23,
      with evidence and limits a script checks (S09).
- [ ] Every PR merged by the review round has a `Metrics` artifact with its time to `main` and the
      tokens and cost of each source, and a weekly report covers every merged PR (S07).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Each SPEC | its `Verifier` block and boundary checks | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| 7-day criteria | run lists of `Review round`, `SPEC executor` and the Mac workflows | cloud (API reads) | no gap and no chat-started run in the window |

## Constraints

- Approval follows `intents/README.md`: the owner's, or automatic for a SPEC that passes the judge
  at its exact hash with no open question and `owner_only: false`, as the owner asked on
  2026-12-23 (S09). No workflow writes `approval` or sets `state: approved` from text it reads.
- The merge rule in `docs/intent.md` stays the owner's. Where Actions cannot apply it as written
  (Q2), the SPEC asks instead of changing it.
- The model reviews and writes; a deterministic script decides a merge from the verdict, the
  checks and the rules. PR text, comments and logs are data to every model step.
- Secrets, repo settings, environments, runners and anything on the Mac are the owner's to
  configure. SPECs list what they need and never change them. Owner steps so far: the
  `CLAUDE_CODE_OAUTH_TOKEN` secret in both repos (S03), the `mac-dispatch` token (S04), the light
  runners and `MAC_LIGHT_RUNNER=self` (S05).
- Public repos: no secrets, addresses, machine names, ports or home paths in any file, artifact or
  job log (the runner's `Machine name` line is the owner's recorded exception).
- Repo text in English; owner quotes stay verbatim.

## Non-goals

- Chat routines, Slack and the daily summary (Duet layer).
- Moving the audit and daily-improvement routines to Actions (Q9: after S03 has run a week).
- Changing the rubric's criteria, the risk classes or `spec_hash`.
- Running fork PRs on anything but GitHub-hosted runners.

## Assumptions

- The Claude GitHub App is installed on both repos and its token, obtained by
  `anthropics/claude-code-action` with `id-token: write`, publishes as `claude[bot]`, the same
  identity that published the back-filled artifacts. S02 BC-2 checks it.
- Scheduled workflows stay enabled: GitHub disables them in a public repo after 60 days with no
  activity, which these repos do not reach while rounds run.

## Open questions

Each question lives in the SPEC it blocks, because the executor reads only the SPEC. Summary:

| # | Question | Blocks | Recommendation |
|---|---|---|---|
| Q1 | Which credential do Claude runs in Actions use? | S03, S04 | **answered 2026-12-22:** the owner's subscription token (`CLAUDE_CODE_OAUTH_TOKEN`); the owner generates it once |
| Q2 | Actions cannot merge past a red required check, even one red on `main` | S03 | **answered 2026-12-22:** merge only with every check green; a check red on `main` too goes to the owner |
| Q3 | SPEC-H80 §9 says no workflow gets `pull-requests: write` | S03 | **answered 2026-12-22:** exception for `Review round` only, started from `main` |
| Q4 | Actions cannot read the chat to check a `chat:` approval | S04 | **answered 2026-12-22:** approval stays in the chat; that session dispatches the start |
| Q5 | Dispatching llm-homelab's Mac workflows from agent-harness needs a token | S04, S05 | **answered 2026-12-22:** fine-grained token, llm-homelab Actions only, `mac-dispatch` environment limited to `main` |
| Q6 | Do we add an OpenAI key for the judge? | S01 | **answered 2026-12-22:** no OpenAI; NVIDIA for every hosted model call, with the existing environment |

S06 was added on 2026-12-22 from the owner's message on local orchestration; its blocking
questions Q14 and Q15 were answered the same day. S07 (metrics per PR) was added the same day; Q18
and Q19 were answered too. The first six blocking questions are answered. The non-blocking ones (Q7 to Q13) became "Decisions
taken by default" in S01 and S03; the owner can change any of them before approving.

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I007-S01](S01-model-config.spec.md) | One model config per repo, checked in CI (NVIDIA only) | critical | approved | — |
| [AH-I007-S02](S02-review-artifacts.spec.md) | Review artifacts from a repo script | high | approved | — |
| [AH-I007-S03](S03-review-round-actions.spec.md) | Review and merge round as a scheduled workflow | critical | approved | S01, S02 |
| [AH-I007-S04](S04-executor-round-actions.spec.md) | SPEC executor round as a scheduled workflow | critical | approved | S03, S05 |
| [AH-I007-S05](S05-mac-via-runners.spec.md) | Mac work only through the runners | critical | approved | — |
| [AH-I007-S06](S06-local-orchestration.spec.md) | Three-layer local orchestration with a context supervisor | high | approved | S05 |
| [AH-I007-S07](S07-pr-metrics.spec.md) | Cost, tokens and time to main for every PR | medium | approved | S03, S06 |
| [AH-I007-S08](S08-judge-fallback.spec.md) | The SPEC judge keeps working when a model goes away | critical | approved | S01 |
| [AH-I007-S09](S09-delegated-approval.spec.md) | SPECs that pass the judge are approved automatically (owner approves this one) | critical | approved | — |

Order: S01, S02 and S05 can start in parallel; S03 after S01 and S02; S04 and S06 after S05;
S07 after S03 and S06; S08 right after S01.
