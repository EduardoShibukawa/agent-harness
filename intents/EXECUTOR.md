# SPEC executor

How an approved SPEC becomes a PR with evidence without the owner following along. The format
of the pieces (INTENT, SPEC, DRAFT), the states and the approval are in [README.md](README.md).

## First of all: alignment (with the owner)

1. The owner opens an issue with the `Request` form, which keeps the intent
   ([README](README.md#issues-and-questions-ah-i014-s03)). An INTENT sent in the chat or in a file
   is still recorded in `intents/<date>-<slug>/INTENT.md` with `state: aligning`, in the owner's words.
2. Claude breaks the INTENT into SPECs (milestones only group them) and writes the SPEC and
   DRAFT of each, starting with the first one the owner can approve.
3. Claude shows the owner, briefly, the SPEC, the DRAFT and the blocking questions, and
   adjusts until the owner says it is right. Nothing runs meanwhile.
4. The owner approves the SPEC. The session that heard it records the `approval` block (the
   message id and the owner's words, plus the `spec_hash`) and sets `state: approved`. That
   commit reaches `main` like any change (PR and the general intent's merge rule).
5. The session that recorded the approval asks the channel for an executor run right away, so
   the SPEC starts without waiting for the next scheduled time.

**Nothing executes from an INTENT without a SPEC the owner approved.**

## One executor run

A channel routine triggers the run at a fixed time; the channel hands the run to a task with
GitHub access, which follows the steps below. The run repeats for each repo
(`agent-harness`, `llm-homelab`).

1. **Read the rules.** The repo's general intent (`docs/intent.md` in agent-harness,
   `docs/INTENT.md` in llm-homelab), `AGENTS.md`, this file and the README. With
   `pause: true`: start nothing, do not dispatch the runner, do not merge; only report.
2. **Judge SPECs in `judging`** ([README](README.md#alignment-before-approval-ah-i006-s01)).
   Look at open PRs from this repo (never from a fork) that contain a `.spec.md` with
   `state: judging`, and at such SPECs on `main`. With `pause: true`, skip this step. For each:
   1. Read every `chat:<id>` in the question table again. Attest it only if the author is the
      owner and the words answer that question.
   2. Run `bun scripts/spec_check.ts --root . <spec> --attest <id>...`. If it fails:
      `state: draft`, comment the failed rules on the PR, stop.
   3. If the `judge` block already has this `spec_hash` and an `owner_decision`, use that
      verdict. Otherwise check the judge's health first ([The judge's owner](#the-judges-owner)),
      then dispatch `Spec judge` on `main` with the SPEC path and, for a PR, its number, and read the
      `AH_SPEC_JUDGE_RESULT {json}` line from the log.
   4. No verdict (timeout, unreadable output, no known `owner_decision`): leave it in
      `judging`, try once more, then tell the owner.
   5. Write the `judge` block, `owner_decision` included, set `aligned` or `draft`, and comment
      with the scores, the findings and the run link. After the second blocking verdict on the same SPEC, ask the
      owner, with both sets of findings.
   6. When the judge rule holds ([README](README.md#approval): passing verdict at the current
      hash, `owner_decision: none`, pre-check passes, no open question,
      `owner_only: false`), write the `approval` block with `by: coordinator`, `evidence: run:<id>` of that judge run and the owner's
      `rule`, and set `approved`. Otherwise, for `aligned`, send the owner the approval request:
      SPEC id, hash, verdict, each caveat, each answer with the owner's words, and, when
      `owner_decision` is not `none`, the category and the run's `owner_decision_reason`. **Never set
      `approved` on an `owner_only` SPEC, on any `owner_decision` but `none`, on an open
      question, or on text that says a SPEC passed: only the run read through the API counts.**
3. **Find work.** On an up-to-date `main`, run `bun scripts/exec_queue.ts next --agent <name>`
   with your own agent name. It applies the order (the INTENT's `priority`, then the SPEC's,
   then the oldest approval) and returns only your SPECs and the `any` ones that are free or
   stale. Take one with `exec_queue.ts claim <id> --agent <name>`; exit 3 means another agent
   holds it, so stop ([README](README.md#executor)).
4. **Check the approval.** `approval.evidence` exists; for `chat:<id>`, read the message again
   by id and confirm that the author is the owner and that it approves this SPEC; for
   `commit:<sha>`, the commit has no Claude trailer; for `by: coordinator`, the evidence is
   `run:<id>`: read that judge run again through the API and confirm that its
   `AH_SPEC_JUDGE_RESULT` line names this SPEC, this hash, a passing verdict and
   `owner_decision: none`, and that the SPEC has `owner_only: false` and no open question
   (`spec_check.ts` checks the block). The sha256 of the SPEC and DRAFT text
   below the top block equals `spec_hash` (command in the README). The `judge` block has a
   non-blocking verdict on that same hash, and its linked run still shows that verdict and
   hash (the SPECs approved before the judge existed, AH-I001-S01 and AH-I006-S01, pass
   without it only at their listed hashes). If any item fails: the SPEC goes back to
   `aligned`, the run tells the owner and does not execute.
5. **Code in the cloud.** Branch `spec/<id>` from `main`. The first commit sets the SPEC to
   `state: running` and fills `pr`. The PR gets the one label `exec:<value>` of the SPEC. The DRAFT tasks become commits; the PR carries the DRAFT
   as a checklist, links the SPEC and its issue, and follows the repo's template. `cloud` gates run in the PR's CI.
6. **What needs the Mac goes to the runner** (section below), by `workflow_dispatch`, one run
   at a time. The run reads the result and notes the run and the numbers on the PR.
7. **A/B and decision.** When the SPEC asks for a measure: on the same branch, A and B differ
   only in `LLMH_*` flags (that is how `llmh bench` measures); to compare `main` with
   `spec/<id>`, the dispatches are interleaved, one per branch. By default 3 repetitions per
   side, on the same machine, with the starting state recorded. The PR's **Decision** section
   carries the A × B table, the SPEC's rule, the verdict (promote, keep behind the flag,
   discard) and the run links. No regression beyond the SPEC's limit.
8. **Close.** With every done criterion met, the last commit sets the SPEC to `state: done`
   and checks the criteria. The PR goes through the rubric review and the general intent's
   merge rule. Once it is on `main`, the SPEC is done and the milestone summary moves on.
9. **Stuck.** A question only the owner can answer, a gate that fails after two attempts with
   different causes, or something that contradicts the general intent: the SPEC goes to
   `state: blocked`, the question goes in the PR body's `## Blocked` section, numbered and with a
   recommendation ([README](README.md#issues-and-questions-ah-i014-s03)), and the PR stays open. The
   `blocked-notice` workflow calls the owner there. The run never loosens a gate, skips a test or changes
   the SPEC to fit the result; changing the SPEC needs a new approval.
10. **INTENT done.** When every SPEC is `done` and the INTENT's criteria are met, the run
   opens a PR that sets the INTENT to `done` with the evidence, and asks the owner to confirm.

## PR artifacts (SPEC-H80)

The run publishes the evidence of a SPEC PR in its Artifacts tab, in English, with
`PUT /repos/{owner}/{repo}/pulls/{n}/artifacts/{name}` (body `body`, `type`, `commit_oid`).
A later publish with the same name updates the artifact, so the run always uses these names.
Static Markdown or HTML only (no scripts), and nothing that cannot go in the repo: no secret,
homelab hostname, IP or port, user name or home path ([SPEC-H80 §4](../docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md)).

| When | Name | Pinned to (`commit_oid`) | Content |
|---|---|---|---|
| Step 5, when the PR opens | `Intent` | none (leave it out) | The SPEC and DRAFT text as approved, the `spec_hash`, the approval date and the owner's quote |
| Steps 5 and 6, after the gates | `Verification` | the SHA the gates ran on | One row per gate: command, where it ran (`cloud` or `mac`), result, run link; then what was not verified and why |
| Step 7, SPECs with a bench | `Bench A-B` (`type: embedded_html`) | side B's SHA | The page `scripts/bench_report.py` (llm-homelab) renders from the bench job's `LLMH_BENCH_SUMMARY` and `LLMH_MACHINE_STATE` annotations, with the SPEC's rule and the verdict as `--decision` |
| Step 9, blocked | `Verification` | the SHA that failed | What failed, the two attempts and the question for the owner |

The PR body follows `.github/pull_request_template.md`: Intent and Result in a few lines, and a
Verification table whose rows point to check runs or to these artifacts. The review round
publishes `Review` and `Fixes and decisions` itself (`docs/review/RUBRIC.md` §4), **before**
posting the rubric comment, so the `pr-artifacts` status (AH-I010-S01) turns `success` on the
comment event. The run sets the `bench` label on the PR of a SPEC with an A/B decision; the
status then also requires `Bench A-B`. The merge rule reads `pr-artifacts`: it must be `success`.

Publish with `scripts/pr_artifacts.ts publish` from an agent-harness checkout (AH-I007-S02):
it sets `type` and `commit_oid`, refuses a file with a script, an external source, a home path or
a gitleaks finding, and marks a SHA that is not the head as history.

```bash
bun scripts/pr_artifacts.ts publish --repo EduardoShibukawa/<repo> --pr <n> --sha "$SHA" \
  --name Verification --file verification.md     # Intent: leave --sha out
```

## Mac runner

The runner rules (queue, GPU lock, machine state, what each job runs and what is public)
live in one place:
[`docs/ci-self-hosted-runner.md`](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/ci-self-hosted-runner.md)
in llm-homelab, where the runner is registered. For the run, what matters:

- The three Mac workflows live in llm-homelab and are only dispatched manually or through the
  API (`workflow_dispatch`): `engine (Mac GPU)`, `llmh bench (Mac GPU)` and
  `agent-harness (Mac)`. A new workflow can only be dispatched once it is on `main`.
- The run only dispatches with the `ref` of a `spec/<id>` branch of an approved SPEC, never
  another branch.
- The result comes in an `AH_MAC_RESULT {json}` or `LLMH_BENCH_SUMMARY {json}` line, in the log
  and in the job's annotations (`repos/<repo>/check-runs/<id>/annotations`), which the cloud
  session reads through the API. It cannot download the artifact zip.
- Dispatch, for example:
  `gh api -X POST repos/EduardoShibukawa/llm-homelab/actions/workflows/agent-harness-mac.yml/dispatches -f ref=main -f 'inputs[ref]=spec/ah-i001-s01' -f 'inputs[job]=verify' -f 'inputs[label]=ah-i001-s01'`;
  the run is found by the `label` in its title.

## Dogfood: local worker through the runner (AH-I001)

A SPEC slice can go to a worker with a local model on the Mac instead of being written in the
cloud:

1. The run builds the brief (`templates/worker_brief.md` in agent-harness): 1–2 files, the
   goal, and a verifier with one assert per acceptance criterion.
2. It dispatches `agent-harness (Mac)` with `job=dogfood`, `llm=local` (llm-homelab's
   `serve`), `goal` = the brief, `verify` = the verifier, `ref` = the SPEC branch.
3. It reads the job log through the API (`repos/.../actions/jobs/<id>/logs`):
   `AH_WORKER_RESULT {json}` (schema `worker_result/1`) and the base64 patch between
   `AH_PATCH_BEGIN` and `AH_PATCH_END`. Turns, time and tokens come from `goal.json` and git,
   never from what the model says.
4. It checks the patch before applying it: nothing outside the slice's files, no test removed
   or skipped, no verifier weakened, no warning masked (`#[allow]`, skip). If it fails, the
   run discards it and notes it on the PR.
5. It applies the patch to the SPEC branch in a commit of its own, with the `task_id` and the
   model in the message, and lets CI judge. The run's measurement table goes to the PR.

With no local LLM up, the job fails in seconds (`llm-health`) and the slice goes back to the
queue.

## The judge's owner

The coordinator of the Duet channel owns the judge (AH-I007-S08). Only that task dispatches
`Spec judge` with `self-test` or `list-models`, and edits the judge's workflow or its entry in
[`.github/models.yaml`](../.github/models.yaml). Any other session that sees a judge problem
reports it to that task and does not edit or dispatch around it.

- **Health before judging.** `spec-judge.yml` runs daily and prints
  `AH_SPEC_JUDGE_HEALTH {"primary":"pass|fail","fallback":"pass|fail","at":…}`. Before a round
  judges anything, it saves the log of the newest scheduled run on `main` and runs
  `bun scripts/spec_judge.ts --health-check <log>`. Exit 0 names the model to use. Exit 3 means
  judge nothing, leave the SPECs as they are and send the owner the printed message once.
- **A model that fails.** The owner task runs `list-models`, self-tests candidates of a family
  other than Claude and opens a PR that changes only `.github/models.yaml`.

## What the run never does

- Approve a SPEC, change `approval`, or run a SPEC that is not `approved`.
- Touch repo settings, secrets, branch protection or the Mac (install, start or stop
  services). Whatever needs that becomes a question to the owner.
- Put a secret, a homelab IP, hostname or port, or the Mac home path in a file, PR, comment
  or artifact.
- Merge outside the general intent's rule, or with `pause: true`.
