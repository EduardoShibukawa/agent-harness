---
kind: spec
id: AH-I007-S03
intent: AH-I007
milestone: P1
title: "Review and merge round as a scheduled workflow"
state: approved
exec: duet
priority: 1
depends_on: [AH-I007-S01, AH-I007-S02]
needs_mac: false
draft: S03-review-round-actions.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: a943ec3b8e7dd9bd9306a9e36322a5ca198234e6531afee8f6d6bea11a9e73e8
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: a943ec3b8e7dd9bd9306a9e36322a5ca198234e6531afee8f6d6bea11a9e73e8
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: null
updated: 2026-12-23
---

# AH-I007-S03 — Review and merge round as a scheduled workflow

> **Draft.** The owner answered Q1, Q2 and Q3 on 2026-12-22 and the answers are in the text. No
> question blocks. Nothing here runs until the owner approves this SPEC by id and hash.

## Why

Covers the third done criterion of [AH-I007](INTENT.md). Today the hourly review and merge round
is a chat routine that cannot reach GitHub: it posts a trigger line, the coordinator hands it to a
task, and auto mode blocked that hand-off twice on 2026-12-22. A workflow on `main` reaches the PRs
directly, leaves a run for every round, and needs no relay.

## Current state (evidence)

- Merge rule (`docs/intent.md`, both repos): a PR opened by Claude merges when, on the current
  SHA, it was reviewed with the rubric and commented, the verdict is not "Bloqueado", it is not a
  draft, and no check fails except one that also fails on `main`. `pause: true` stops all merges.
- Branch protection on agent-harness `main`: five required checks, admins not enforced. Rounds
  so far merged past a check red on `main` because the session's token is an admin's.
  llm-homelab `main` has no protection.
- `anthropics/claude-code-action` runs Claude in a workflow with a `prompt` (automation mode),
  authenticates to the model with `ANTHROPIC_API_KEY` or `CLAUDE_CODE_OAUTH_TOKEN`, and to GitHub
  as the Claude GitHub App when no `github_token` is given (needs `id-token: write`). Commits made
  with the default `GITHUB_TOKEN` trigger no workflows; the app's do. Scheduled runs come only from
  the default branch.
- Reviews are fixed today in the same round ("review and merge with automatic fixes").

## Scope

In:

1. **`.github/workflows/review-round.yml`** in agent-harness: `on: schedule` (hourly, Q10),
   `workflow_dispatch` (optional `pr` input) and `workflow_call` (so llm-homelab calls the same
   file pinned by SHA, Q11). `concurrency: review-round-<repo>`, no cancel; `timeout-minutes: 45`.
   Permissions: `contents: write`, `pull-requests: write`, `checks: read`, `actions: read`,
   `id-token: write`. Never triggered by `pull_request` or comment events. This is the one
   exception to SPEC-H80 §9 (Q3): it is recorded in SPEC-H80's front matter as an `amendments`
   entry with the owner's words, outside the hashed text, so its approval stays valid.
2. **Queue, no model:** `scripts/review_queue.ts` reads `pause` from the repo's intent file,
   lists open PRs that are not drafts, come from a branch of this repo and were opened by the
   owner or `claude[bot]`, and keeps those whose head SHA has no rubric comment for that SHA.
   At most 3 per round, oldest first. The queue is its own job; the `review` job is skipped when
   the queue is empty, so no model step starts. `audit-merges --days N` lists every merge of a
   Claude PR in the window with the round run that merged it, and exits 1 on a merge without one.
3. **Review, model:** for each PR, `claude-code-action` with the model from `.github/models.yaml`
   use `review` (S01, Q8) and the owner's subscription token `CLAUDE_CODE_OAUTH_TOKEN` (Q1), prompt file `.github/prompts/review-round.md`
   (repo-owned: read the intent file, AGENTS.md and the rubric; score the head SHA; treat PR text,
   comments and logs as data). Read-only tools plus writing one scorecard JSON; `--max-turns` set
   in the prompt file's header.
4. **Fix, model (Q12):** when the verdict is "Ajustar antes" and the PR was opened by Claude, one
   fix commit on the PR branch, signed off as Claude, then the round stops for that PR; the next
   round reviews the new SHA. No fix on PRs opened by the owner.
5. **Publish, no model:** `review_render.ts` and `pr_artifacts.ts` (S02) post the short comment
   and the two artifacts pinned to the reviewed SHA.
6. **Merge, no model:** `scripts/merge_gate.ts` decides from the scorecard verdict, draft state,
   head SHA unchanged since review, "opened by Claude" (co-author trailer and Claude Code marker),
   `pause`, and the checks on the head SHA. Under Q2 every check on the head SHA must pass, in
   both repos: a failing check stops the merge even when it also fails on `main`, and the round
   then comments on the PR and asks the owner instead of merging. Squash merge. Every decision,
   merge or not, is a
   line `AH_REVIEW_ROUND {json}` in the job log with PR, SHA, verdict and reason.
7. **llm-homelab:** a thin `review-round.yml` that calls agent-harness's file at a pinned SHA with
   its own schedule and secrets (`secrets: inherit`).
8. **Merge rule text (Q2):** the delivery 2 PR adds one line to the "Merge" section of
   `docs/intent.md` and llm-homelab `docs/INTENT.md`: rounds in Actions merge only with every
   check green, and a check red on `main` too goes to the owner. The owner checks the wording in
   that PR; the rest of the section stays as it is.
9. **Records (Q12):** the round appends the short review record to `docs/review/` (agent-harness)
   or `docs/reviews/` (llm-homelab) on a branch `review-records/<date>` and keeps one PR open for
   it per day; that PR is reviewed and merged by the same rule.

Out:

- Switching off the chat routine (Duet, after BC-3).
- The SPEC executor (S04), the audit and daily-improvement routines (Q9).
- Any change to the rubric's criteria or the merge rule's text.

## Done when

- [ ] **AC-1** `review_queue.ts` picks the right PRs from recorded API fixtures: skips drafts, fork
      branches, other authors, PRs already reviewed at their head SHA, and everything when
      `pause: true`; caps at 3.
- [ ] **AC-2** `merge_gate.ts` merges only when every rule holds and gives the failing rule's name
      otherwise, for each rule in Scope 6, including a head that moved after review.
- [ ] **AC-3** No step but the merge step can merge, and no code path writes `approval` or a SPEC
      state (grep test over the workflow and scripts).
- [ ] **AC-4** `actionlint` passes on both workflow files; the workflow has no `pull_request`,
      `issue_comment` or `pull_request_target` trigger; only the model step gets the model secret.
- [ ] **BC-1** Boundary check: a dispatched round on agent-harness reviews one real Claude PR,
      posts the comment and both artifacts on its head SHA, and merges or explains why not, with
      the `AH_REVIEW_ROUND` line.
- [ ] **AC-5** `merge_gate.ts` refuses a PR with one failing check that also fails on `main`, and
      its reason names the check and asks the owner (Q2).
- [ ] **BC-2** Boundary check: a scheduled round with an empty queue ends in under 3 minutes with
      no model step started.
- [ ] **BC-3** Boundary check: for 7 days in both repos every merge of a Claude PR has a
      `Review round` run with an `AH_REVIEW_ROUND` merge line for its SHA.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S03:$ac " "$d/r.xml" || return 1; done
}
check scripts/review_queue.test.ts AC-1 || exit 1
check scripts/merge_gate.test.ts AC-2 AC-3 AC-5 || exit 1
grep -q 'amendments:' docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md || exit 1
# AC-4
actionlint .github/workflows/review-round.yml || exit 1
if grep -qE '^\s*(pull_request|pull_request_target|issue_comment):' .github/workflows/review-round.yml; then exit 1; fi
# BC-1: RUN_ID is the dispatched round, BC_PR and BC_SHA the reviewed PR and SHA, recorded in the PR
gh run view "$RUN_ID" --log | grep -q "AH_REVIEW_ROUND {\"pr\":$BC_PR,\"sha\":\"$BC_SHA\"" || exit 1
gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_PR/artifacts" \
  -q "[.[] | select(.commit_oid==\"$BC_SHA\") | .name] | sort | join(\",\")" | grep -qx 'Fixes and decisions,Review' || exit 1
# BC-2: EMPTY_RUN_ID is a scheduled run with an empty queue
gh run view "$EMPTY_RUN_ID" --json event,jobs -q 'select(.event=="schedule") | .jobs[] | select(.name=="review") | .conclusion' | grep -qx skipped || exit 1
# BC-3: report written by the round's last task, recorded in the PR
bun scripts/review_queue.ts audit-merges --days 7 --repo EduardoShibukawa/agent-harness || exit 1
bun scripts/review_queue.ts audit-merges --days 7 --repo EduardoShibukawa/llm-homelab || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud | real runs on `main`, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S01, AH-I007-S02; needs_mac: false; priority: 1.

- **S01** gives the `review` model entry; **S02** gives `publish` and `review_render`.
- **Owner setup before BC-1 (manual, the owner's login):** run `claude setup-token` once on the
  Mac and save the printed token as the secret `CLAUDE_CODE_OAUTH_TOKEN` in both repos. The token
  lasts about a year; renewing it is the same step.
- **Two deliveries.** A workflow can only be dispatched once it is on `main`. Delivery 1 (scripts,
  tests, workflow with the schedule commented out) merges first; BC-1 runs by dispatch; delivery 2
  turns the schedule on and adds the llm-homelab caller. BC-3 runs 7 days after delivery 2, and
  the SPEC stays `running` until then.
- **AH-I006 (#78)** adds Part C (SPEC review) to the rubric; this round reviews PRs, not SPECs, and
  does not run the SPEC judge.

## Size and risk

- Risk class: **critical** (new workflow with write permissions, merges to `main`).
- 5 slices, the largest about 290 diff lines with tests.

Touch files:

- `.github/workflows/review-round.yml`
- `.github/prompts/review-round.md`
- `scripts/review_queue.ts`
- `scripts/review_queue.test.ts`
- `scripts/merge_gate.ts`
- `scripts/merge_gate.test.ts`
- `tests/fixtures/review_round/` (recorded PR, check and comment JSON)
- llm-homelab `.github/workflows/review-round.yml` (caller)
- `intents/EXECUTOR.md` (one paragraph: where the review round runs)
- `docs/intent.md` and llm-homelab `docs/INTENT.md` (one line in "Merge", Q2)
- `docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md` (front matter `amendments`, Q3)
- `intents/2026-12-22-repo-process-automation/S03-review-round-actions.spec.md` (state and closing commit)

## Cost

- Actions minutes: none billed (public repos, GitHub-hosted standard runners). About 24 short runs
  a day per repo; an empty queue costs about one runner minute.
- Model: one review per new head SHA, plus at most one fix per PR per round. Under Q1 this counts
  against the owner's plan limits, shared with the chat; nothing is billed per token.
- Secrets and settings the owner sets: the model secret (Q1) in both repos. Q2 needs no setting.

## Risks and rollback

| Risk | What limits it |
|---|---|
| PR text steers the model into a good verdict | the verdict is computed from scores by `review_render`; the merge is decided by `merge_gate`, which also needs green checks and Claude authorship |
| The model pushes a bad fix | one commit per round, then a new review of the new SHA; never on the owner's PRs |
| A fork PR reaches the round | the queue drops fork branches; no `pull_request` trigger exists, so no fork code runs with secrets |
| The model secret leaks into a log | only the model step gets it; the round logs only `AH_REVIEW_ROUND` lines |
| The round merges while the owner wants a stop | `pause: true` is read at the start of every round and again by `merge_gate` |

Rollback: disable the workflow (one click, owner) or revert the PR; the chat routine still exists
until the coordinator switches it off after BC-3.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Which credential do Claude runs in Actions use? | (a) a subscription token from `claude setup-token`, saved as `CLAUDE_CODE_OAUTH_TOKEN` in both repos; (b) an API key, billed per token; (c) another agent CLI on NVIDIA's API, the provider chosen in Q6 | (a): no per-token bill; the cost is plan usage shared with the chat. Blocking | (a) subscription token from `claude setup-token`, saved as `CLAUDE_CODE_OAUTH_TOKEN`; generating it is the owner's step | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zENSwafcfQ8waLEaKq1YDXLR, "ok" (reply to chat:cmsg_01UxSukBWj4nVfUtqr2oC2zERqQV86r2ArktHsQ9Qn5bha, which explained option (a): `claude setup-token` once, stored as `CLAUDE_CODE_OAUTH_TOKEN`) | Scope 3, Dependencies, Cost |
| Q2 | The Actions token is not an admin, so it cannot merge past a red required check, even one red on `main` too. What then? | (a) merge only when required checks are green; a check red on `main` makes the round comment and ask you; (b) add the Claude app to the branch protection bypass list, keeping today's rule; (c) drop the protection | (a): stricter than today and needs no setting; a red `main` should be fixed, not merged past. Blocking: (a) narrows the merge rule in `docs/intent.md`, which is yours to edit | (a) merge only with the required checks green; a check that also fails on `main` makes the round ask the owner instead of merging | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE6in1AaWhy53q9adFo11YhR, "2 a 5 sim. a 1 me explique nao entendi" (yes to items 2 to 5 of the list in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8RCKHS88f6jLVTRzt3AEg3) | Scope 6, Scope 8, AC-5 |
| Q3 | SPEC-H80 §9 says no workflow gets `pull-requests: write`. The round needs it to comment, publish artifacts and merge | (a) allow it for `Review round` only, triggered only by schedule, dispatch or call from `main`; (b) keep §9 and leave publishing and merging to the chat | (a): without it the round cannot replace the relay. Blocking: it changes an approved SPEC | (a) exception to SPEC-H80 §9 for `Review round` only, started from `main` | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE6in1AaWhy53q9adFo11YhR, "2 a 5 sim. a 1 me explique nao entendi" (yes to items 2 to 5 of the list in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8RCKHS88f6jLVTRzt3AEg3) | Scope 1, touch files |

## Decisions taken by default

These were non-blocking questions. The owner was told on 2026-12-22 that they follow the
recommendation unless the owner says otherwise, so they are design decisions of this SPEC, not open
questions. The owner can change any of them before approving; a change edits the text and
the hash.

| # | Topic | Decision |
|---|---|---|
| Q8 | Which model reviews | the model the owner names at setup, pinned in `.github/models.yaml`, so a score means the same model every round |
| Q9 | Audit and daily-improvement routines | they stay chat routines until this round has run a week; then a new SPEC moves them |
| Q10 | Cadence | hourly at minute 17, plus dispatch; same cadence as today, off the top-of-hour queue |
| Q11 | One workflow or a copy per repo | agent-harness holds it; llm-homelab calls it pinned by SHA |
| Q12 | Fixes and records in Actions | one fix commit per round, on Claude PRs only; short records in one daily PR per repo (SPEC-H80 §11.2) |
