---
kind: draft
spec: AH-I006-S01
updated: 2026-12-22
---

# DRAFT of AH-I006-S01

> **Aligned with the SPEC, awaiting owner approval.** One slice is one worker brief and one or more commits.

| # | Task | Acceptance | Size (diff lines) | Where | Depends on |
|---|---|---|---|---|---|
| 1 | Pre-check: structure, language, leaks, sizes, front matter line | AC-1, AC-2 | ~290 | cloud | PR #69 on `main` |
| 2 | Pre-check: question evidence, states and hashes | AC-3, AC-4 | ~280 | cloud | 1 |
| 3 | Judge script: codex call, scores to verdict, one run per hash | AC-5, AC-6 | ~280 | cloud | 2 |
| 4 | Rubric Part C, workflow, fixtures and `spec-check` task | AC-7 (rubric and task) | ~260 | cloud | 3 |
| 5 | Merge delivery 1, then run the self-test from `main` and check two real comments | BC-1, BC-2 | 0 | cloud | 4 on `main` |
| 6 | README, EXECUTOR and templates switch to the new flow | AC-7 | ~200 | cloud | 5, PR #72 on `main` |

If BC-1 fails, slice 6 does not start: the SPEC goes to `blocked` with the scores of each run.

## Touch files per task

- **1:** `scripts/spec_check.ts`, `scripts/spec_check.test.ts`
- **2:** `scripts/spec_evidence.ts`, `scripts/spec_check.ts`, `scripts/spec_check.test.ts`
- **3:** `scripts/spec_judge.ts`, `scripts/spec_judge.test.ts`
- **4:** `docs/review/RUBRIC.md`, `.github/workflows/spec-judge.yml`, `mise.toml`, `tests/fixtures/intents/*`
- **6:** `intents/README.md`, `intents/EXECUTOR.md`, `intents/_templates/SPEC.md`, `intents/_templates/INTENT.md`

## Proposed text

The text below follows the owner's answers of 2026-12-22: every recommendation, with NVIDIA as the provider for Q1 and Q2.

### `_templates/SPEC.md`: states and `judge` block

```yaml
state: draft           # draft | questions | judging | aligned | approved | running | blocked | done | dropped
judge:                 # written by the executor from the judge run, never by the author
  verdict: null        # blocked | adjust | ready_with_caveats | ready
  family: null         # must differ from the author's family
  model: null          # the model the run reports, not the one requested
  rubric: null         # "RUBRIC v2 §C"
  spec_hash: null      # hash of the judged text
  at: null
  findings: null       # link to the PR comment, which links the run
```

### `_templates/SPEC.md` and `_templates/INTENT.md`: question table

```markdown
| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | | (a) ; (b) | | | chat:<id> or comment URL, then "the owner's exact words" | section or AC |
```

### `README.md`: new rows of the SPEC state table

| State | Means | The executor |
|---|---|---|
| `questions` | the text is complete, the owner still has questions to answer | does not touch it |
| `judging` | all answers are in the text, waiting for the pre-check and the judge | judges it |
| `aligned` | judged with no blocking verdict, waiting for the owner's approval | does not touch it |

### `EXECUTOR.md`: new step, before "find work"

> **Judge SPECs in `judging`.** Look at open PRs from this repo (never from a fork) that contain a
> `.spec.md` with `state: judging`. With `pause: true`, skip this step. For each one:
>
> 1. Read every `chat:<id>` in the question table again. Attest it only if the author is the owner
>    and the words answer that question.
> 2. Run `spec_check.ts` with the attested ids. If it fails: `state: draft`, comment the failed
>    rules on the PR, stop.
> 3. If the `judge` block already has this `spec_hash`, use that verdict. Otherwise dispatch
>    `Spec judge` on `main` with the PR number and the SPEC path, and read the
>    `AH_SPEC_JUDGE_RESULT {json}` line from the log.
> 4. No verdict (timeout, unreadable output): leave it in `judging`, try once more, then tell the
>    owner.
> 5. Write the `judge` block, set `aligned` or `draft`, and comment with the scores, the findings
>    and the run link. After the second blocking verdict on the same SPEC, ask the owner.
> 6. For `aligned`, send the approval request: SPEC id, hash, verdict, each caveat, and each
>    answer with the owner's words. **Never fill `approval` and never set `approved`.**

The existing "check the approval" step also compares `approval.spec_hash` with `judge.spec_hash`
and reads the linked run again.

### `RUBRIC.md`: Part C, "SPEC review", appended as the last section

| ID | Criterion | 2 when |
|---|---|---|
| SC1 | Verifiable ACs | A command can prove each AC true or false; no "works well" or "is robust". **0 when any AC has no command that proves it**; 1 only when every AC has a command and one proves less than the AC says |
| SC2 | Real check | At least one check calls the real boundary (process, API, model), not a fake |
| SC3 | Scope and non-goals | What is in and what is out are explicit, and no AC falls outside the scope |
| SC4 | Dependencies and order | SPECs and open PRs it needs or collides with are named, and the order works |
| SC5 | Risk and rollback | Real failure modes with a limit for each, and a rollback that works |
| SC6 | Alignment | It serves a priority in `docs/intent.md` and its INTENT, and contradicts neither |
| SC7 | Answers incorporated | Each owner answer is visible in the section it names; 2 when there were no questions |
| SC8 | Slice size | Each slice fits one worker (about 300 diff lines) and is useful alone |
| SC9 | Subtraction | Nothing in it could be deleted without failing an AC |
| SC10 | Verifier lessons | Test names are asserted, `TMPDIR` is private, a skipped or missing test fails |

No N/A in Part C. Each score cites the section it is based on; each score below 2 comes with the
change that would make it 2. IDs start with SC because Part A already uses C1 to C5.

### `spec-judge.yml`: contract

- Only `workflow_dispatch`, only from `main`; `contents: read` and `pull-requests: read`.
- Inputs: PR number and SPEC path, or `self-test`. The scripts and the rubric come from `main`;
  the SPEC, DRAFT and INTENT come from the PR head as data and are never executed.
- `self-test` judges the planted fixture three times and the good one once, prints
  `AH_SPEC_JUDGE_SELFTEST {json}` and fails when any planted run does not block.
- Environment `openai-integration` (NVIDIA's key). Model `nvidia/nemotron-3-ultra-550b-a55b`, base URL
  `https://integrate.api.nvidia.com/v1` and codex 0.94.0 pinned; `--sandbox read-only`, a fresh
  `CODEX_HOME` per run, the provider given by `-c` flags and the output schema in the prompt.
