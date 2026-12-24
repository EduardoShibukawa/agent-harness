---
kind: spec
id: AH-I007-S07
intent: AH-I007
milestone: P3
title: "Cost, tokens and time to main for every PR"
state: approved
exec: duet
priority: 2
depends_on: [AH-I007-S03, AH-I007-S06]
needs_mac: true
draft: S07-pr-metrics.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: f8e7687ceb736af19fc9f638bbd97e687f229df3ba93809d6602b6ffce645bae
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: f8e7687ceb736af19fc9f638bbd97e687f229df3ba93809d6602b6ffce645bae
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: null
updated: 2026-12-23
---

# AH-I007-S07 — Cost, tokens and time to main for every PR

> **Draft.** The owner answered Q18 and Q19 on 2026-12-22 and the answers are in the text. No
> question blocks. Nothing here runs until the owner approves this SPEC by id and hash.

## Why

The owner's request of 2026-12-22, in the owner's words:
"metrificar o custo por PR? haha e o numero de tokens, e a velocidade para ele entrar na main?".
Today nothing says what a PR cost or how long it took to land, so neither the process changes of
this INTENT nor the Duet versus local comparison of S06 can be judged over time.

## Current state (evidence)

- GitHub has every timestamp needed for speed: first commit, PR opened, each push, each check
  run, the rubric comments, the merge.
- Claude Code transcripts record usage per message with the git branch it ran on, so local tokens
  can be summed per branch, read-only (Invariant 1). S06's `session_cost.ts` reads them.
- Dogfood goal runs write `goal_run/1` records with tokens and `head_sha` (AH-I002-S04, #82).
- `anthropics/claude-code-action` writes an execution file per run with the run's usage, for the
  Actions rounds of S03 and S04.
- Claude Duet shows usage per account in Settings > Usage, not per task, so a Duet thread's cost
  cannot be tied to one PR today.
- The subscription and NVIDIA's API are not billed per token, so a dollar figure is an equivalent,
  not a bill (Q18).

## Scope

In:

1. **`scripts/pr_metrics.ts`**, no model, three subcommands:
   - `github --pr <n>`: time from the first commit to merge and from PR opened to merge, time spent
     as draft, number of pushes, review rounds (rubric comments), CI re-runs, and whether every
     check passed on the first push. Reads only the GitHub API.
   - `usage --branch <ref>`: sums the usage that reaches the PR from three sources and names each:
     Actions rounds (execution files of S03 and S04 runs on that PR), local sessions
     (`AH_SESSION_COST` lines per branch from S06's Mac job), and dogfood (`goal_run/1` records whose
     `head_sha` is on the branch). A source with no data is `not_measured`, never zero.
   - `week --from <date>`: one Markdown table of every PR merged in the week, with the medians per
     repo and per execution place (Actions, local, Duet).
2. **Cost (Q18):** tokens are always shown per source. A USD equivalent is added from a price
   table per model in `.github/models.yaml` (S01), with the date the prices were read; the table
   says it is an equivalent at public prices, not what was paid.
3. **Duet (Q19):** a PR worked from a Claude Duet thread shows Duet usage as `not_measured`. The
   weekly report adds one line with the Duet credit used that week, as read from Settings > Usage
   by the owner or the coordinator, without splitting it across PRs.
4. **Per PR:** the review round (S03) publishes a `Metrics` artifact right after it merges a PR,
   pinned to the merge commit, with the `github` and `usage` output. No new workflow permission:
   the round already writes artifacts.
5. **Weekly:** the review round's first run on Mondays writes `docs/reports/metrics/<year>-W<nn>.md`
   from `week` into its daily records PR (S03 Q12), so the record lands through the normal merge.
   PRs merged by hand appear there too.

Out:

- Measuring the chat itself (Duet layer) beyond the weekly usage line.
- Changing any process because of the numbers; that goes through new INTENTs.

## Done when

- [ ] **AC-1** `pr_metrics.ts github` computes every time and count from recorded API fixtures of
      three real merged PRs, matching hand-checked values.
- [ ] **AC-2** `usage` sums each source from fixtures, marks a missing source `not_measured`, and
      prints no path, message text or session id.
- [ ] **AC-3** The USD equivalent uses the price table and its date, and a model missing from the
      table gives `no_price`, never a guess.
- [ ] **AC-4** `week` renders the table and medians from fixtures and fails on a PR row with a
      missing field.
- [ ] **BC-1** Boundary check: one PR merged by the review round has a `Metrics` artifact on its
      merge commit with the GitHub metrics and at least one measured usage source.
- [ ] **BC-2** Boundary check: one weekly report is on `main` with every PR merged that week in
      both repos.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S07:$ac " "$d/r.xml" || return 1; done
}
check scripts/pr_metrics.test.ts AC-1 AC-2 AC-3 AC-4 || exit 1
# BC-1: BC_PR is a PR merged by the review round, recorded in this SPEC's PR
merge=$(gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_PR" -q .merge_commit_sha)
gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_PR/artifacts" \
  -q ".[] | select(.name==\"Metrics\" and .commit_oid==\"$merge\") | .name" | grep -qx Metrics || exit 1
# BC-2: WEEK is the report's file name, recorded in this SPEC's PR
test -f "docs/reports/metrics/$WEEK.md" || exit 1
bun scripts/pr_metrics.ts week --check "docs/reports/metrics/$WEEK.md" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud | real artifact and report, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S03, AH-I007-S06; needs_mac: true; priority: 2.

- **S03** merges and publishes; this SPEC adds the `Metrics` step to its merge path and the
  weekly report to its records PR.
- **S06** gives the per-branch local usage from the Mac job.
- **S01** holds the price table in `.github/models.yaml`.
- **AH-I002-S04** (#82) gives the dogfood records; without it dogfood usage is `not_measured`.
- `github` needs none of these, so slice 1 can start as soon as this SPEC is approved.

## Size and risk

- Risk class: **medium** (read-only metrics; one step added to the review round).
- 4 slices, the largest about 260 diff lines with tests.

Touch files:

- `scripts/pr_metrics.ts`
- `scripts/pr_metrics.test.ts`
- `tests/fixtures/pr_metrics/` (recorded PRs, execution files, cost lines, goal records)
- `.github/models.yaml` (price table, both repos)
- `.github/workflows/review-round.yml` (one step after merge, one Monday step)
- `docs/reports/metrics/` (weekly reports, written by the round)
- `intents/2026-12-22-repo-process-automation/S07-pr-metrics.spec.md` (state and closing commit)

## Cost

- Actions minutes: none billed; the script uses no model.
- The weekly Duet line needs one read of Settings > Usage per week by the owner or the coordinator.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A dollar figure is read as a bill | every figure says "equivalent at public prices" and carries the price date (Q18) |
| A missing source reads as zero cost | `not_measured` is a value of its own, and the weekly table counts it |
| Usage text leaks private content | aggregates only; AC-2 plants paths, text and ids |

Rollback: remove the step from the review round; the script stays unused.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q18 | How do we show cost? | (a) tokens per source always, plus a USD equivalent at public prices with the price date; (b) tokens only | (a): dollars are easier to compare, and the date and the word "equivalent" keep them honest, since the subscription and NVIDIA are not billed per token. Blocking: you asked for cost | (a) tokens per source always, plus a USD equivalent at public prices with the price date | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEGyuuHBgx7DFRfGLJcvw52S, "Pode seguir as 4" (yes to the four recommendations listed in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEFChBqa3CxeQzFrJvSkGsdP) | Scope 2 |
| Q19 | Claude Duet shows usage per account, not per task. What do we do for Duet PRs? | (a) per PR `not_measured`; once a week, the Duet credit used that week, read from Settings > Usage, as one line; (b) read the usage page before and after every Duet task | (a): (b) costs you a step per task and still mixes in the chat's own usage. Blocking: only you or the coordinator can read that page | (a) `not_measured` per PR; one weekly line with the Duet credit used that week | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEGyuuHBgx7DFRfGLJcvw52S, "Pode seguir as 4" (yes to the four recommendations listed in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEFChBqa3CxeQzFrJvSkGsdP) | Scope 3 |

## Decisions taken by default

Non-blocking, taken as recommended unless the owner says otherwise before approving; a change
edits the text and the hash.

| # | Topic | Decision |
|---|---|---|
| Q20 | Speed | both times are reported, first commit to merge and PR opened to merge, plus time as draft, so waiting on the owner shows apart |
| Q21 | Where | a `Metrics` artifact per PR from the review round, and a weekly report in `docs/reports/metrics/` through the records PR |
