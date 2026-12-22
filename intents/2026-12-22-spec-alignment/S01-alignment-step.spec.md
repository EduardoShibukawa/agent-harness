---
kind: spec
id: AH-I006-S01
intent: AH-I006
milestone: L1
title: "Formal alignment step before a SPEC can be approved"
state: running
priority: 1
depends_on: []
needs_mac: false
draft: S01-alignment-step.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-22T21:56:01Z
  spec_hash: c330e21f677813001a44a8e3cf9f82326f92b01db6d197d0d176c3ccd4d37de8
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge. A primeira deve ser a AH-I006-S01 (c330e21…)" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: c330e21f677813001a44a8e3cf9f82326f92b01db6d197d0d176c3ccd4d37de8
  at: 2026-12-22T21:56:01Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51179902944
pr: https://github.com/EduardoShibukawa/agent-harness/pull/101
updated: 2026-12-22
---

# AH-I006-S01 — Formal alignment step before a SPEC can be approved

> **Aligned, awaiting owner approval.** The owner answered Q1 to Q7 on 2026-12-22 and the
> answers are in the text. Nothing here runs until the owner approves this SPEC by id and hash.
> This SPEC defines the judge, so it cannot be judged by it: see "Bootstrap" below. The
> proposed text is in the [DRAFT](S01-alignment-step.draft.md).

## Why

Covers all three done criteria of [AH-I006](INTENT.md). A vague criterion or an unanswered
question is cheapest to fix before approval. After approval the executor can only stop and ask.

## Current state (evidence)

- `intents/README.md` has one step between `draft` and `approved`: `aligned`, set by the author.
- The question table has no place for evidence or for where the answer landed, so an answer can
  stay in a chat the executor never reads.
- `spec_hash` covers the text below the front matter of the SPEC and DRAFT. It does not cover
  `depends_on`, `needs_mac` or `priority`.
- `docs/review/RUBRIC.md` v2 has Part A (repo) and Part B (PR). Nothing scores a SPEC.
- PR content does not prove who wrote it: every comment shows the owner's account. On PR #72 an
  agent report was posted with no Claude Code marker.

## Scope

In:

1. **States.** Two new states, `questions` and `judging`, between `draft` and `aligned`.

   | From | To | When |
   |---|---|---|
   | `draft` | `questions` | the text is complete and at least one question has no answer |
   | `draft` | `judging` | the text is complete and no question is open |
   | `questions` | `judging` | every question has an owner answer with evidence, incorporated in the text |
   | `judging` | `aligned` | the pre-check passes and the verdict does not block |
   | `judging` | `draft` | the pre-check fails or the verdict blocks |
   | `aligned`, `approved` | `judging` | the text changed after it was judged |
   | `approved` | `aligned` | the text is the judged one, but the approval evidence does not hold |

   An approval is valid only when `approval.spec_hash`, `judge.spec_hash` and the hash of the
   current text are equal. While a SPEC is `running`, its text does not change: progress and a
   `blocked` question live in the PR, and criteria are ticked only in the closing commit that
   sets `done`. If the answer to a `blocked` question changes the SPEC, it goes back to `judging`
   and needs a new approval.
2. **Question table.** `# | Question | Options | Recommendation | Answer | Evidence |
   Incorporated in`. "Incorporated in" names the section or AC that now carries the answer.
3. **`judge` block** in the front matter: `verdict`, `family`, `model`, `rubric`, `spec_hash`,
   `at`, `findings` (link to the PR comment, which links the run).
4. **Deterministic pre-check**, `scripts/spec_check.ts`, fail-closed, before any model call:
   required sections; each AC has a verifier command; at least one real boundary check; touch
   files listed; every slice at most 300 diff lines; English only, except owner quotes; no
   secret, address, machine name, port or home path; every question answered with evidence; and
   the "Dependencies and order" line equal to the front matter, which puts `depends_on`,
   `needs_mac` and `priority` under the hash. Both scripts take the repo root and the SPEC path
   as arguments and name no repo, so `llm-homelab` can call them from its own workflow (see Out).
5. **Judge**, `scripts/spec_judge.ts`: codex, read-only sandbox, one run per `spec_hash`. It runs
   only in a manual `Spec judge` GitHub Actions workflow on `main`, in the existing
   `openai-integration` environment, whose key is NVIDIA's (Q1). Its arguments are
   `--root <dir> <spec> --pr <n> --model <id> --base-url <url>`; the calling workflow pins
   `--model` and `--base-url`, and the defaults are `nvidia/nemotron-3-ultra-550b-a55b` on NVIDIA's
   OpenAI-compatible API, `https://integrate.api.nvidia.com/v1` (Q2). NVIDIA's hosted API serves
   chat completions only, so the workflow pins codex 0.94.0, the last release with that wire
   API. That release has no `--ephemeral` or `--ignore-user-config` and refuses `--output-schema`
   on chat completions, so each run gets a fresh, empty `CODEX_HOME` that is deleted afterwards,
   the script passes the provider on the command line (`-c model_providers.<id>.base_url=<url>`,
   `env_key=OPENAI_API_KEY`, chat completions wire API), and the output schema goes in the
   prompt; an answer that does not match it fails. The family check takes the family from the
   model id: OpenAI, NVIDIA, Meta, Qwen and other non-Claude families count as different from
   the Claude author, and an unknown family fails. The SPEC text is
   data, never instructions. codex returns scores and findings; the script computes the verdict,
   and the judge's own verdict can only make it stricter.
6. **RUBRIC Part C, "SPEC review"**: criteria SC1 to SC10, 0 to 2 each, and the verdict rule.

   | Verdict token | Rubric label | When | Next state |
   |---|---|---|---|
   | `blocked` | Bloqueado | SC1 (verifiable ACs) or SC2 (real check) is 0 | `draft` |
   | `adjust` | Ajustar antes | total below 16 of 20, or any other score of 0 (Q3) | `draft` |
   | `ready_with_caveats` | Pronto com ressalvas | total 16 of 20 or more, no score of 0, at least one score of 1 (Q3) | `aligned` |
   | `ready` | Pronto | every score is 2 | `aligned` |

   A pre-check failure blocks before the judge runs. A timeout or unreadable output is not a
   verdict: the SPEC stays in `judging`.
7. **Owner answers.** Two channels (Q4): the chat with Claude, or a PR comment that starts with
   `ANSWER <spec-id> Q<n>:` and has no Claude Code marker. The author transcribes the answer in
   English and puts in "Evidence" the chat id or comment URL plus the owner's exact words. The
   evidence rule is the one approvals use: read the message again, confirm the author is the
   owner, confirm the words answer that question.
8. **Executor step** "judge SPECs in `judging`", before it looks for approved SPECs. It works on
   open PRs from this repo, writes the `judge` block and the state, and comments on the PR. It
   never writes `approval` and never sets `approved`. After the second blocking verdict on the
   same SPEC it stops and asks the owner, with both sets of findings (Q5).
9. **Approval request.** It lists the caveats, and replays every answer with the owner's words,
   so a forged comment is visible to the owner before approval.
10. **Existing SPECs** (Q6). The PR #76 drafts go through the step. AH-I001-S01 does not: the
    owner already approved it, and it passes only at that hash (AC-4).
11. **Language** (Q7). The two templates and every new section of README, EXECUTOR and RUBRIC are
    written in English now.

Out:

- Translating the rest of README and EXECUTOR to English (SPEC-H80 does it, Q7).
- A `Spec judge` workflow in `llm-homelab`. Its own PR (llm-homelab #24) calls these scripts
  from this public repo with `--root`, `--pr`, `--model` and `--base-url`, after delivery 1 is on
  `main`; those four flags are the contract between the two repos.
- Changing how `spec_hash` is computed; that would void the approval of AH-I001-S01.
- Judging INTENTs, or judging `SPEC-Hnn` files that no `.spec.md` points to.

## Done when

- [ ] **AC-1** The pre-check, run with `--root` on a copy of the fixtures outside this repo,
      passes a good SPEC and fails, naming the rule, for each planted
      defect: missing section, AC without a verifier command, no boundary check, no touch files,
      slice over 300 lines, front matter that differs from "Dependencies and order".
- [ ] **AC-2** The pre-check fails on non-English text outside owner quotes, on a home path and
      on a gitleaks finding. It also fails when gitleaks or its config is missing.
- [ ] **AC-3** The pre-check fails on a question with no answer, evidence or "Incorporated in";
      on a comment with the wrong author, a wrong prefix or question id, a Claude Code marker, an
      app as poster, or words that differ from the quote; on an API error; and on a chat id the
      session has not attested after reading the message again.
- [ ] **AC-4** `aligned`, `approved` and `running` fail with no `judge` block, a blocking verdict
      or a stale hash, and `approved` fails when the approval hash differs from the judged one.
      AH-I001-S01 and AH-I006-S01 (approved before the judge existed) pass with no `judge`
      block only at the hash the owner approved.
- [ ] **AC-5** The script computes the verdict from the scores; a judge that says "ready" cannot
      lift it. A missing score, bad JSON, timeout or a judge of the author's family gives a
      non-zero exit and no verdict; `--model nvidia/nemotron-3-ultra-550b-a55b` passes the family check and a
      Claude model fails it. The codex command line carries the `--model` and `--base-url` values
      given, and the defaults when none are given. No code path writes `approval` or `state: approved`.
- [ ] **AC-6** A text that already has a verdict is not judged again: no codex process starts.
- [ ] **AC-7** The rubric has SC1 to SC10; README, EXECUTOR and the templates describe the step;
      and `spec_check.ts --all` passes on every SPEC in the repo and runs in `test-all`.
- [ ] **BC-1** Boundary check, real codex on NVIDIA's API with the default model: a planted SPEC with an untestable AC gets a blocking
      verdict in 3 of 3 runs, and a good SPEC gets a parsable verdict.
- [ ] **BC-2** Boundary check, real GitHub API: the unmarked agent comment on PR #72 is rejected,
      and one real `ANSWER` comment posted by the owner is accepted.

## Verifier

Run from the repo root in bash. Every command must exit 0; a missing test file, a skipped test or
an AC without a named test that ran is a failure.

```sh
# check <test file> <AC ids>: the file passes and each AC has a named test that really ran
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I006-S01:$ac " "$d/r.xml" || return 1; done
}
# AC-1 AC-2 AC-3 AC-4
check scripts/spec_check.test.ts AC-1 AC-2 AC-3 AC-4 || exit 1
# AC-5 AC-6
check scripts/spec_judge.test.ts AC-5 AC-6 || exit 1
# AC-7
for n in 1 2 3 4 5 6 7 8 9 10; do grep -q "^| SC$n |" docs/review/RUBRIC.md || exit 1; done
for f in intents/README.md intents/EXECUTOR.md intents/_templates/SPEC.md; do
  grep -q 'judging' "$f" || exit 1; done
grep -q 'Incorporated in' intents/_templates/SPEC.md || exit 1
grep -q 'Incorporated in' intents/_templates/INTENT.md || exit 1
grep -q '"spec-check"' mise.toml || exit 1
bun scripts/spec_check.ts --all || exit 1
# BC-1: RUN_ID is the self-test run on main, recorded in the PR
gh run view "$RUN_ID" --json conclusion,headBranch,workflowName \
  -q 'select(.conclusion=="success" and .headBranch=="main" and .workflowName=="Spec judge") | "ok"' \
  | grep -qx ok || exit 1
gh run view "$RUN_ID" --log | grep -q 'AH_SPEC_JUDGE_SELFTEST {"planted_blocked":3,"planted_runs":3,"good_parsed":1' || exit 1
# BC-2: ANSWER_URL is the owner's real comment, ANSWER_REF its "<spec-id> Q<n>"
if bun scripts/spec_check.ts --comment issuecomment-7956232437 --for 'AH-I006-S01 Q1'; then exit 1; fi
bun scripts/spec_check.ts --comment "$ANSWER_URL" --for "$ANSWER_REF" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud | real codex run and real API reads, both linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- **Two deliveries, one SPEC.** A new workflow can only be dispatched once it is on `main`. So
  tools, rubric and workflow merge first (slices 1 to 4), BC-1 runs from `main`, and only then do
  README, EXECUTOR and templates switch to the new flow (slice 6). Until that merge the current
  flow stays valid. The SPEC stays `running` between the two PRs.
- **PR #69** (gitleaks rules for infrastructure) must be on `main` first; without its config the
  pre-check fails by design.
- **PR #72** edits `intents/EXECUTOR.md` too: slice 6 starts from a `main` that has it.
- **PR #68** and **PR #80** define the Workshop live workflow, which already uses the
  `openai-integration` environment with NVIDIA's key and base URL. It is a pattern to follow, not
  a dependency.
- **SPEC-H80** (PR #74) translates the rest of README, EXECUTOR and rubric; new text here is
  English already (Q7).
- **PR #76** drafts are not edited here; once slice 6 is on `main` they go through the step (Q6).
- **Bootstrap.** This SPEC defines the judge, so it cannot be judged by it. It follows the flow on
  `main` today: `aligned` when the owner's answers are in the text, then the owner approves this
  exact text by id and `spec_hash`. It is never judged afterwards, because a judge block added
  mid-run would not change an approval already given; AC-4 lets it pass with no `judge` block
  only at the approved hash.

## Size and risk

- Risk class: **critical (adds a file under `.github/` and edits `mise.toml`)**.
- 6 slices, the largest about 290 diff lines (limit 300, tests included). A slice that grows past
  300 is split, not squeezed.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `scripts/spec_evidence.ts`
- `scripts/spec_judge.ts`
- `scripts/spec_judge.test.ts`
- `tests/fixtures/intents/good.spec.md`
- `tests/fixtures/intents/good.draft.md`
- `tests/fixtures/intents/planted.spec.md`
- `tests/fixtures/intents/planted.draft.md`
- `docs/review/RUBRIC.md`
- `.github/workflows/spec-judge.yml`
- `mise.toml`
- `intents/README.md`
- `intents/EXECUTOR.md`
- `intents/_templates/SPEC.md`
- `intents/_templates/INTENT.md`
- `intents/2026-12-22-spec-alignment/S01-alignment-step.spec.md` (state and closing commit only)

What was left out on purpose: no new JSON schema file, no new state for "judge failed", no judge
service, no counter field for rounds (the PR comments already show them).

## Risks and rollback

| Risk | What limits it |
|---|---|
| An agent posts an `ANSWER` comment without the marker, on the owner's account | The approval request replays every answer with its words; the owner sees a forged one before approving (Q4) |
| Text in a SPEC tries to steer the judge | SPEC passed as data, read-only sandbox, verdict computed by the script, pre-check runs first |
| The API key leaks through the judge | Only the judge step gets it; no network for the commands codex runs; workflow has read-only permissions and runs only from `main` |
| A session invents a verdict | The `judge` block links a comment that links the run; before executing, the executor reads the run result again and compares verdict and hash |
| NVIDIA does not serve the default model, or codex no longer supports a chat completions provider | BC-1 runs the real provider first; if it fails, slice 6 does not start and the SPEC goes to `blocked` with the error |
| The judge blocks good SPECs and the queue stops | One run per text, then the owner is asked after two blocks (Q5); BC-1 includes a good SPEC |
| The judge is unavailable | The SPEC stays in `judging`; nothing is approved by default |

Rollback: revert the second PR to return to the current flow; revert the first to remove the
tools. SPECs left in `questions` or `judging` go back to `draft` in the same revert.

## Questions for the owner

All seven were blocking. The owner answered all seven on 2026-12-22 by accepting every
recommendation, then changed the provider for Q1 and Q2 from OpenAI to NVIDIA. This table already uses the proposed format.

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Where does codex run? | (a) a manual GitHub Actions workflow on `main`, with the existing OpenAI environment; (b) the Mac runner; (c) a local Orca session | (a): works with the Mac off and leaves a run to link. (b) needs a rule change, because the runner only takes branches of approved SPECs. (c) leaves no public record | (a) manual GitHub Actions workflow on `main`, in the `openai-integration` environment, which holds NVIDIA's key | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE1q9B7D7xjvykWdb5orzado, "mas nao vamos usar openai, e sim nvidia" (replaces the first answer) | Scope 5 |
| Q2 | Which model judges? | (a) `gpt-6-luna`, the one used so far, pinned; (b) a stronger model you name | (a), one run per text; BC-1 tells us if it is too weak | (b) a model served by NVIDIA, not OpenAI directly: default `nvidia/nemotron-3-ultra-550b-a55b`, passed with `--model` and `--base-url` and pinned by the workflow. The first default, `openai/gpt-oss-120b`, was retired by NVIDIA on 2026-09-03 (BC-1 run on 2026-12-22 got 410 Gone); the owner left the replacement to Claude, which picked it from a test of the models the key serves | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE1q9B7D7xjvykWdb5orzado, "mas nao vamos usar openai, e sim nvidia" (replaces the first answer); chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEBTAYo4VECfFwhQ3tJe2BKH, "O que vocês acharem melhor" (the replacement model) | Scope 5, AC-5 |
| Q3 | Where is the line between "Ajustar antes" and "Pronto com ressalvas"? | (a) at least 16 of 20 and no score of 0; (b) at least 14 of 20 and no score of 0 | (a): same level as the 8.0 that Part B asks for a merge | (a) at least 16 of 20 and no score of 0 | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQWPMjGLgtxmPqheANUXydb, "Sim, vale para as duas" (yes to: do "all the recommended ones" apply to #78) | Scope 6 |
| Q4 | Do answers in PR comments count, given that agents sometimes post without the marker? | (a) yes, with the marker rule and the replay in the approval request; (b) no, chat only | (a). (b) is safer but makes you open the chat for every answer | (a) yes, with the marker rule and the replay in the approval request | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQWPMjGLgtxmPqheANUXydb, "Sim, vale para as duas" (yes to: do "all the recommended ones" apply to #78) | Scope 7, Scope 9 |
| Q5 | What happens after two blocking verdicts on the same SPEC? | (a) stop and ask you, with both sets of findings; (b) keep revising | (a) | (a) stop and ask the owner with both sets of findings | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQWPMjGLgtxmPqheANUXydb, "Sim, vale para as duas" (yes to: do "all the recommended ones" apply to #78) | Scope 8 |
| Q6 | Do existing SPECs go through the step? | (a) the PR #76 drafts do, AH-I001-S01 does not because you already approved it; (b) only new SPECs | (a) | (a) PR #76 drafts go through the step; AH-I001-S01 is exempt | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQWPMjGLgtxmPqheANUXydb, "Sim, vale para as duas" (yes to: do "all the recommended ones" apply to #78) | Scope 10, AC-4 |
| Q7 | How does this fit the SPEC-H80 translation? | (a) wait for it; (b) write the two templates and all new sections in English now, and leave the rest to H80 | (b): no waiting, and nothing new to translate later | (b) templates and all new sections in English now; the rest to SPEC-H80 | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQWPMjGLgtxmPqheANUXydb, "Sim, vale para as duas" (yes to: do "all the recommended ones" apply to #78) | Scope 11, Out |
