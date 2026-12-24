---
kind: spec
id: AH-I009-S05
intent: AH-I009
milestone: O3
title: "Rounds sign as the App; the merge rule recognises it"
state: aligned
exec: duet
priority: 3
depends_on: [AH-I009-S04, AH-I007-S03]
needs_mac: false
draft: S05-round-identity-and-merge-rule.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 29b06926a08445c68d726686ad5e38675d9eabb3818f59bd7be0a5ed6508f23d
  at: 2026-12-23T01:50:19Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51221634423
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I009-S05 — Rounds sign as the App; the merge rule recognises it

> **Draft.** Q2 (an architecture decision: it edits the merge rule) is taken by default under
> the owner's standing instruction; the owner confirms it when approving (see the table at the
> end). Nothing here runs until the owner approves this SPEC by id and hash. The merge rule is the
> owner's, so its text changes only with this approval.

## Why

Covers the last done criterion of [AH-I009](INTENT.md). Once the App of S04 exists, the rounds in
Actions should push, open, comment, publish artifacts and merge as the App, and the merge rule
should read the App's authorship directly instead of inferring Claude's work from a trailer. Chat
sessions keep acting through the owner's account (Q1 in S04), so the rule needs both paths.

## Current state (evidence)

- `docs/intent.md` "Merge" and ADR-H13: "opened by Claude" means commits authored or co-authored
  by Claude and the Claude Code mark in the description, "every PR shows the owner's account on
  GitHub".
- AH-I007-S03 (draft) adds a deterministic script that decides merges from the verdict, the checks
  and the rules, and publishes review artifacts as `claude[bot]` through
  `anthropics/claude-code-action`. AH-I007-S04 (draft) adds the executor round.
- SPEC-H80 §4 rule 2: one publisher per artifact name; a second identity creates a second
  artifact.
- After S04, an App token can open PRs and merge, with no ruleset bypass.

## Scope

In:

1. **`scripts/opened_by_claude.ts`:** one function and CLI, `openedByClaude(pr, commits)`: true
   when the PR author is the App's bot login (read from the org variable `XBUKA_APP_SLUG` or a
   flag), or when every commit is authored or co-authored by Claude and the body carries the
   Claude Code mark; false otherwise, and false for an App-authored PR whose head branch is not
   in the same repo. AH-I007-S03's merge script calls it instead of its own test.
2. **Merge rule:** `docs/intent.md` "Merge" gains one sentence: a PR authored by the Xbuka App
   counts as opened by Claude. Nothing else in the rule changes (verdict, draft, checks, `pause`).
3. **ADR:** the next free ADR-H number, "Round identity: the Xbuka App in Actions, the owner's
   account in chat sessions", amending ADR-H13's definition of "opened by Claude"; ADR-H13 gets
   one `amended_by` line.
4. **Rounds:** the `Review round` and `SPEC executor` workflows of AH-I007 mint the App token (S04
   rules) and pass it to `claude-code-action` and to their push, PR, comment, artifact and merge
   steps. Each artifact name moves to the App as its single publisher in the same PR; artifacts
   already on older PRs stay as they are.
5. **EXECUTOR.md:** a short "Identity" table: chat sessions (owner's account, Claude trailer and
   mark), Actions rounds (the App), the owner (his account, no trailer); and that SPECs editing
   `.github/workflows/` are pushed by a chat session, since the App has no Workflows permission.
6. **Duet layer (not a done criterion):** the coordinator points the Duet project at the Xbuka
   repos, updates its routines and the Slack mirror, and switches off the chat relays that the
   rounds replace, and reports it.

Out:

- Changing the verdict, the risk classes, the rubric or the review itself.
- Giving the App to chat sessions.
- Rewriting artifacts or comments on PRs merged before this SPEC.

## Done when

- [ ] **AC-1** `opened_by_claude.ts` returns the expected answer for: an App-authored PR, a chat
      PR with trailer and mark, a chat PR missing the mark, an owner PR with no trailer, and an
      App-authored PR from another repo's branch (fixtures).
- [ ] **AC-2** AH-I007-S03's merge script imports `openedByClaude` and has no other authorship
      test (grep test over `scripts/`).
- [ ] **AC-3** `docs/intent.md`, the new ADR and EXECUTOR.md state the identities of Scope 5, and
      ADR-H13 names the new ADR.
- [ ] **AC-4** `app_token_check.ts` (S04) passes on the round workflows and finds no
      `GITHUB_TOKEN` or `claude[bot]` token used to push, merge or publish an artifact there.
- [ ] **BC-1** Boundary check: one PR opened by a round as the App is reviewed, gets the rubric
      comment and the `Review` artifact from the App on its head SHA, and merges by the rule with
      every check green; linked in the PR.
- [ ] **BC-2** Boundary check: one PR opened by a chat session (owner's account, trailer and mark)
      merges by the same rule after the change; linked in the PR.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I009-S05:$ac " "$d/r.xml" || return 1; done
}
check scripts/opened_by_claude.test.ts AC-1 AC-2 || exit 1
# AC-3: the identities are written in the rule, the ADR and EXECUTOR.md
grep -q 'XBUKA_APP_SLUG' intents/EXECUTOR.md || exit 1
grep -q 'Xbuka' docs/intent.md || exit 1
grep -q 'amended_by' docs/adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md || exit 1
# AC-4: the round workflows use only the App token to write
bun scripts/app_token_check.ts --repo . --rounds || exit 1
# BC-1, BC-2: APP_PR and CHAT_PR are PR numbers recorded in the PR
for p in "$APP_PR" "$CHAT_PR"; do
  gh api "repos/Xbuka/agent-harness/pulls/$p" --jq .merged | grep -qx true || exit 1
done
gh api "repos/Xbuka/agent-harness/pulls/$APP_PR" --jq .user.login | grep -qx "${XBUKA_APP_SLUG}\[bot\]" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud (API reads) | one App PR and one chat PR merged by the rule |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I009-S04, AH-I007-S03; needs_mac: false; priority: 3.

- **AH-I007-S03** brings the review round and its merge script; without it there is no round to
  sign. If AH-I007-S04 is `done` too, its executor round switches in the same PR; if not, its
  executor reads EXECUTOR.md and starts with the App.
- **S04** must have its smoke run green (BC-2 there).
- The workflow edits are pushed by a chat session (the App has no Workflows permission).

## Size and risk

- Risk class: **high** (changes who counts as Claude for the merge rule).
- 4 slices, the largest about 220 diff lines with tests.

Touch files:

- `scripts/opened_by_claude.ts`, `scripts/opened_by_claude.test.ts`, `tests/fixtures/opened_by_claude/`
- AH-I007-S03's merge script (import only)
- `.github/workflows/` round workflows of AH-I007 (token source only)
- `docs/intent.md` ("Merge", one sentence)
- `docs/adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md` (`amended_by`), new ADR file
- `intents/EXECUTOR.md` ("Identity")
- `intents/2026-12-22-org-migration-xbuka/S05-round-identity-and-merge-rule.spec.md` (state and
  closing commit)

## Cost

- None billed.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A PR from another repo's branch passes as the App's | `openedByClaude` requires the head branch in the same repo; AC-1 fixture |
| Two copies of an artifact on one PR | each name moves to the App in one PR; older PRs keep their single publisher |
| The rule drifts between the doc and the script | the script is the only authorship test (AC-2); the doc points to it |
| Chat-session PRs stop merging | BC-2 checks one after the change |

Rollback: revert the round workflows to their previous token and the merge rule sentence; the
App stays installed but unused.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q2 | Does a PR authored by the App count as "opened by Claude" in the merge rule? | (a) yes, alongside the trailer rule for chat sessions; (b) no, App PRs keep the trailer rule only | (a): the author is a fact GitHub records, harder to fake than a trailer | (a), taken by default under the owner's standing instruction; architecture decision, the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 1, Scope 2, Scope 3 |
