---
kind: spec
id: AH-I006-S01
intent: AH-I006
milestone: L1
title: "Formal alignment step before a SPEC can be approved"
state: draft
priority: 1
depends_on: []
needs_mac: false
draft: S01-alignment-step.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I006-S01 — Formal alignment step before a SPEC can be approved

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> It describes the change; README, EXECUTOR, templates and rubric are not edited yet. The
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
   `needs_mac` and `priority` under the hash.
5. **Judge**, `scripts/spec_judge.ts`: codex, read-only sandbox, one run per `spec_hash`. The
   SPEC text is data, never instructions. codex returns scores and findings; the script computes
   the verdict, and the judge's own verdict can only make it stricter.
6. **RUBRIC Part C, "SPEC review"**: criteria SC1 to SC10, 0 to 2 each, and the verdict rule.

   | Verdict token | Rubric label | When | Next state |
   |---|---|---|---|
   | `blocked` | Bloqueado | SC1 (verifiable ACs) or SC2 (real check) is 0 | `draft` |
   | `adjust` | Ajustar antes | below the line in Q3 | `draft` |
   | `ready_with_caveats` | Pronto com ressalvas | on or above the line, with at least one score of 1 | `aligned` |
   | `ready` | Pronto | every score is 2 | `aligned` |

   A pre-check failure blocks before the judge runs. A timeout or unreadable output is not a
   verdict: the SPEC stays in `judging`.
7. **Owner answers.** Two channels: the chat with Claude, or a PR comment that starts with
   `ANSWER <spec-id> Q<n>:` and has no Claude Code marker. The author transcribes the answer in
   English and puts in "Evidence" the chat id or comment URL plus the owner's exact words. The
   evidence rule is the one approvals use: read the message again, confirm the author is the
   owner, confirm the words answer that question.
8. **Executor step** "judge SPECs in `judging`", before it looks for approved SPECs. It works on
   open PRs from this repo, writes the `judge` block and the state, and comments on the PR. It
   never writes `approval` and never sets `approved`.
9. **Approval request.** It lists the caveats, and replays every answer with the owner's words,
   so a forged comment is visible to the owner before approval.

Out:

- Translating README and EXECUTOR to English (SPEC-H80 does it).
- Changing how `spec_hash` is computed; that would void the approval of AH-I001-S01.
- Judging INTENTs, or judging `SPEC-Hnn` files that no `.spec.md` points to.

## Done when

- [ ] **AC-1** The pre-check passes a good SPEC and fails, naming the rule, for each planted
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
      AH-I001-S01 passes only at the hash the owner already approved.
- [ ] **AC-5** The script computes the verdict from the scores; a judge that says "ready" cannot
      lift it. A missing score, bad JSON, timeout or a judge of the author's family gives a
      non-zero exit and no verdict. No code path writes `approval` or `state: approved`.
- [ ] **AC-6** A text that already has a verdict is not judged again: no codex process starts.
- [ ] **AC-7** The rubric has SC1 to SC10; README, EXECUTOR and the templates describe the step;
      and `spec_check.ts --all` passes on every SPEC in the repo and runs in `test-all`.
- [ ] **BC-1** Boundary check, real codex: a planted SPEC with an untestable AC gets a blocking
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
- **PR #68** defines the first workflow that uses the OpenAI environment. It is a pattern to
  follow, not a dependency.
- **SPEC-H80** (PR #74) translates README, EXECUTOR and rubric: see Q7.
- **PR #76** drafts are not edited here: see Q6.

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
| The judge blocks good SPECs and the queue stops | One run per text, then the owner is asked after two blocks (Q5); BC-1 includes a good SPEC |
| The judge is unavailable | The SPEC stays in `judging`; nothing is approved by default |

Rollback: revert the second PR to return to the current flow; revert the first to remove the
tools. SPECs left in `questions` or `judging` go back to `draft` in the same revert.

## Questions for the owner

All seven are blocking. This table already uses the proposed format.

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Where does codex run? | (a) a manual GitHub Actions workflow on `main`, with the existing OpenAI environment; (b) the Mac runner; (c) a local Orca session | (a): works with the Mac off and leaves a run to link. (b) needs a rule change, because the runner only takes branches of approved SPECs. (c) leaves no public record | | | |
| Q2 | Which model judges? | (a) `gpt-6-luna`, the one used so far, pinned; (b) a stronger model you name | (a), one run per text; BC-1 tells us if it is too weak | | | |
| Q3 | Where is the line between "Ajustar antes" and "Pronto com ressalvas"? | (a) at least 16 of 20 and no score of 0; (b) at least 14 of 20 and no score of 0 | (a): same level as the 8.0 that Part B asks for a merge | | | |
| Q4 | Do answers in PR comments count, given that agents sometimes post without the marker? | (a) yes, with the marker rule and the replay in the approval request; (b) no, chat only | (a). (b) is safer but makes you open the chat for every answer | | | |
| Q5 | What happens after two blocking verdicts on the same SPEC? | (a) stop and ask you, with both sets of findings; (b) keep revising | (a) | | | |
| Q6 | Do existing SPECs go through the step? | (a) the PR #76 drafts do, AH-I001-S01 does not because you already approved it; (b) only new SPECs | (a) | | | |
| Q7 | How does this fit the SPEC-H80 translation? | (a) wait for it; (b) write the two templates and all new sections in English now, and leave the rest to H80 | (b): no waiting, and nothing new to translate later | | | |
