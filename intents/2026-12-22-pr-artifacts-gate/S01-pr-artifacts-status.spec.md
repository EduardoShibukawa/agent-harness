---
kind: spec
id: AH-I010-S01
intent: AH-I010
milestone: G1
title: "pr-artifacts status in both repos"
state: approved
priority: 1
depends_on: []
needs_mac: false
draft: S01-pr-artifacts-status.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:15Z
  spec_hash: 1fb9ae5a879366140ef94713fee8a14217d848f129be2df6f58c4011291b2489
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 1fb9ae5a879366140ef94713fee8a14217d848f129be2df6f58c4011291b2489
  at: 2026-12-23T01:39:37Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/102#issuecomment-7975245135
pr: null
updated: 2026-12-23
---

# AH-I010-S01 — `pr-artifacts` status in both repos

> **Draft.** No blocking question. Nothing here runs until the owner approves this SPEC by id
> and hash.

## Why

Covers all three done criteria of [AH-I010](INTENT.md). SPEC-H80 says merge gates are check
runs, not artifacts; this SPEC turns "the artifacts are there" into a status the merge rule can
read, so no round has to remember.

## The rule

Evaluated on the PR's current head SHA `H`. "Claude PR" is the definition in the merge rule
(commits by or co-authored by Claude and the Claude Code mark in the body).

| # | Artifact | Required when | Pin |
|---|---|---|---|
| R1 | `Intent` | a PR that adds or changes a SPEC (`intents/**/*.spec.md`, `docs/**/specs/**`) or has a `spec/*` head branch, from the moment it opens | any (undated is normal) |
| R2 | `Verification` | head branch `spec/*` | a commit of the PR |
| R3 | `Bench A-B` (`embedded_html`) | the PR has the label `bench` (the executor sets it for a SPEC with an A/B decision) | a commit of the PR |
| R4 | `Review` and `Fixes and decisions` | every PR, once a rubric comment for `H` exists | `H` |

Status `pr-artifacts` on `H`:

- `failure` when R1 applies and is missing, or when a rubric comment for `H` exists and any
  of R2–R4 that applies is missing or R4 is pinned to another commit. The description lists the
  missing names, nothing else.
- `pending` when R1 holds and no rubric comment for `H` exists yet ("waiting for review").
- `success` when every rule that applies holds.
- Owner PRs (not Claude PRs): R1–R3 do not apply; R4 applies once reviewed. The owner still
  merges them.
- This mechanizes the rule already in the Merge section of both intent files ("Every PR comes
  with its artifacts", 2026-12-22). SPEC-H80 still asks every PR to publish `Intent`; the
  status only fails on what the intent file requires, so the two never disagree.
- No exception for docs-only PRs (INTENT question 1).

## Scope

In:

1. **`scripts/pr_artifacts_check.ts`** (agent-harness, Bun, no dependencies): a pure function
   `evaluate(pr, comments, artifacts, commits)` → `{state, missing[]}`, and a CLI that reads the
   PR, its issue comments, its artifacts (`commit_oid=all`) and its commits through the REST API
   and sets the commit status. `--dry-run` prints instead of writing.
2. **`.github/workflows/pr-artifacts.yml`** in agent-harness: on `pull_request` (opened,
   synchronize, reopened, ready_for_review, labeled, unlabeled), `issue_comment` (created,
   edited; PR comments only) and `workflow_dispatch` (input `pr`). Permissions
   `pull-requests: read`, `statuses: write`. Checks out the default branch only and runs the
   script with `GITHUB_TOKEN`. Concurrency group per PR.
3. **llm-homelab** gets the same workflow, which checks out `EduardoShibukawa/agent-harness` at
   `main` (public, no token) and runs the same script with its own `GITHUB_TOKEN`; one rule, one
   place.
4. **Docs:** the "Every PR comes with its artifacts" line in the Merge section of both intent
   files adds "checked by the `pr-artifacts` status, which must be `success`"; `docs/review/RUBRIC.md` §4 and `intents/EXECUTOR.md` say the round publishes the
   artifacts **before** posting the rubric comment, so the status flips on the comment event;
   the executor sets the `bench` label on a bench SPEC PR.

Out:

- Publishing (AH-I007-S02), branch protection (owner), judging artifact content (review).

## Done when

- [ ] **AC-1** `evaluate` gives `failure`/`pending`/`success` and the exact missing names for
      each row of the rule, including: PR that changes a SPEC without `Intent` → `failure`; reviewed head with
      `Review` pinned to an older commit → `failure`; owner PR before review → `success` (nothing
      applies yet); `spec/*` reviewed without `Verification` → `failure`. Tests with fixtures, no
      network.
- [ ] **AC-2** The CLI with `--dry-run` on a recorded API response prints the same result as
      `evaluate`, and writes nothing.
- [ ] **AC-3** The workflow has exactly `pull-requests: read` and `statuses: write`, no
      `pull_request_target`, and no checkout of the PR head (checked by a test that parses the
      YAML).
- [ ] **AC-4** Merge section of both intent files, RUBRIC §4 and EXECUTOR updated as in Scope 4.
- [ ] **BC-1** Boundary check, real repos: one PR in each repo shows `pr-artifacts` = `pending`
      after it opens with `Intent`, and `success` after the review round publishes `Review` and
      `Fixes and decisions` and posts the comment, without a manual re-run.

## Verifier

Run from the repo root in bash (agent-harness, then llm-homelab for the lines marked LH). Every
command must exit 0; a missing test file, a skipped test or an AC without a named test that ran
is a failure.

```sh
# check <test file> <AC ids>: the file passes and each AC has a named test that really ran
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I010-S01:$ac " "$d/r.xml" || return 1; done
}
# AC-1 AC-2 AC-3
check scripts/pr_artifacts_check.test.ts AC-1 AC-2 AC-3 || exit 1
# AC-4
grep -q 'pr-artifacts' docs/intent.md || exit 1
grep -q 'pr-artifacts' docs/review/RUBRIC.md || exit 1
grep -q 'pr-artifacts' intents/EXECUTOR.md || exit 1
grep -q 'bench' intents/EXECUTOR.md || exit 1
# AC-4 (LH): same lines in llm-homelab, run from its root
#   grep -q 'pr-artifacts' docs/INTENT.md && grep -q 'pr-artifacts' docs/review/RUBRIC.md
# BC-1: AH_PR and LH_PR are the two PRs recorded in the Verification artifact
for r in "EduardoShibukawa/agent-harness $AH_PR" "EduardoShibukawa/llm-homelab $LH_PR"; do
  set -- $r
  sha=$(gh api "repos/$1/pulls/$2" --jq .head.sha)
  gh api "repos/$1/commits/$sha/statuses" --jq '[.[]|select(.context=="pr-artifacts")|.state]' \
    | grep -q '"pending"' || exit 1
  gh api "repos/$1/commits/$sha/status" \
    --jq '.statuses[]|select(.context=="pr-artifacts")|.state' | grep -qx success || exit 1
done
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| Rule and CLI tests | `bun test scripts/pr_artifacts_check.test.ts` | cloud (PR CI `Test`) | all pass |
| Workflow shape | same test file, YAML case | cloud | AC-3 holds |
| Live status | `pr-artifacts` on one PR per repo | cloud | BC-1 holds |

## Decision (A/B)

None: no measurement.

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- Independent of AH-I007-S02 (publishing script): this SPEC only reads artifacts.
- Slices 1 to 4 land in agent-harness first; the llm-homelab PR (slice 5) checks out
  agent-harness `main`, so it starts after they merge. BC-1 runs last, on one new PR per repo.

## Size and risk

- Risk class: **critical (adds a workflow under `.github/` in both repos)**.
- 6 slices, the largest about 200 diff lines (limit 300, tests included).

Touch files:

- `scripts/pr_artifacts_check.ts`
- `scripts/pr_artifacts_check.test.ts`
- `tests/fixtures/pr_artifacts/` (recorded API responses)
- `.github/workflows/pr-artifacts.yml`
- `docs/intent.md`
- `docs/review/RUBRIC.md`
- `intents/EXECUTOR.md`
- llm-homelab: `.github/workflows/pr-artifacts.yml`, `docs/INTENT.md`, `docs/review/RUBRIC.md`

## Risks and rollback

- `issue_comment` runs on any PR comment; the job only reads and sets one status, and runs the
  default branch's script, never PR code. A fork PR cannot get `statuses: write` beyond its own
  status context.
- An API outage leaves the status `pending`, never `success`; the merge round waits.
- Rollback: delete the workflow; the merge round goes back to checking by hand.

## Questions for the owner

None. Turning `pr-artifacts` on as a required status in branch protection is a repository
setting, so it stays the owner's step after BC-1 holds; until then the merge round reads the
status.
