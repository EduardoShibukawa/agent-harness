---
kind: spec
id: AH-I009-S04
intent: AH-I009
milestone: O3
title: "A GitHub App with minimal permissions for the Actions rounds"
state: aligned
exec: duet
priority: 3
depends_on: [AH-I009-S01, AH-I009-S03]
needs_mac: true
draft: S04-rounds-github-app.draft.md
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
  spec_hash: ddabd75bc3e5201454ba85b753bec6824bb8d5a49da9d50082963b7aa1755bd3
  at: 2026-12-23T01:46:06Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51220894056
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I009-S04 — A GitHub App with minimal permissions for the Actions rounds

> **Draft.** Q1 (an architecture decision) and Q3 are taken by default under the owner's standing
> instruction; the owner confirms them when approving (see the table at the end). Nothing here
> runs until the owner approves this SPEC by id and hash. Creating and installing the App and
> storing its key are the owner's steps.

## Why

Covers the sixth done criterion of [AH-I009](INTENT.md). The rounds of AH-I007 need to open PRs,
push, merge, publish PR artifacts and dispatch Mac jobs from Actions. A per-job token minted from
an App owned by Xbuka does that with listed permissions, expires within an hour, shows a bot as
the author, and replaces the fine-grained `mac-dispatch` token, which is tied to the owner's
account and has to be rotated by hand.

## Current state (evidence)

- Every PR, commit and merge shows the owner's account; the merge rule tells Claude's work apart
  by its co-author trailer and the Claude Code mark (`docs/intent.md`, ADR-H13).
- AH-I007-S04 (draft, Q5 answered 2026-12-22) plans a fine-grained token with Actions access to
  llm-homelab only, in an agent-harness `mac-dispatch` environment limited to `main`.
  AH-I007-S03 publishes review artifacts and comments as `claude[bot]` through
  `anthropics/claude-code-action`.
- SPEC-H80 §4: artifacts are published with `PUT /repos/{o}/{r}/pulls/{n}/artifacts/{name}`; a
  PUT by another identity creates a second artifact with the same name.
- A token minted from an App starts workflows when it pushes or opens a PR (the `GITHUB_TOKEN`
  of a run does not), so PRs from the rounds get their required checks.
- Chat sessions in Duet act through the owner's GitHub connection and cannot hold an App key
  (Q1).

## Scope

In:

1. **The App (owner creates it, owned by Xbuka):** name `xbuka-rounds` (or the owner's pick),
   no webhook, not public, installed on `agent-harness` and `llm-homelab` only. Repository
   permissions and nothing else: Contents read and write; Pull requests read and write; Actions
   read and write; Checks read; Commit statuses read; Metadata read. No Workflows, Administration,
   Secrets, Environments or organization permission: a SPEC that edits `.github/workflows/` is
   pushed by a chat session, not by a round.
2. **Key and id:** the private key as `XBUKA_APP_PRIVATE_KEY` in an `xbuka-app` environment in
   each repo, deployment branches `main` only; the App id and slug as org variables `XBUKA_APP_ID` and
   `XBUKA_APP_SLUG` (added to S02's expected-state file).
3. **Minting:** `actions/create-github-app-token`, pinned by SHA, in each job that needs it, with
   `repositories:` and `permission-*` inputs naming only what that job uses (for example the Mac
   dispatch step: `repositories: llm-homelab`, `permission-actions: write`). The token is passed
   to steps through `env`, never as an argument, and never to a step that runs PR code.
4. **`scripts/app_token_check.ts`:** reads every workflow of a repo and fails when a job mints an
   App token without `permission-*` inputs, asks for a permission outside the list of Scope 1,
   mints it in a job triggered by `pull_request` or `pull_request_target`, or uses the job outside
   the `xbuka-app` environment; and when any workflow still names the `mac-dispatch` environment
   or its secret. Runs in the same CI step as S01's checks.
5. **Allowlists:** the App's bot login (`<slug>[bot]`) joins `EduardoShibukawa` and `claude[bot]`
   in the self-hosted allowlists of `ci.yml`, `engine.yml`, `engine-mac-gpu.yml` and
   `cuda-colab.yml`, so PRs from the rounds can use the light runner like the owner's.
6. **Replace the dispatch token:** where AH-I007-S04's workflow reads the `mac-dispatch` token, it
   mints an App token instead; then the owner revokes the fine-grained token and deletes the
   `mac-dispatch` environment. AH-I007's SPEC texts are not edited.
7. **Runbook** section "GitHub App" in `docs/reference/xbuka-org.md`: create, permissions,
   install on the two repos, key in the environments, id in the org variable, how to rotate the
   key, how to revoke the old token.

Out:

- Which identity each round uses and the merge rule text (S05).
- Giving the App to chat sessions (Q1).
- Any bypass on the rulesets (S03 gives the App none).

## Done when

- [ ] **AC-1** `app_token_check.ts` passes on both repos' workflows and fails on fixtures with: a
      mint without `permission-*`, a `permission-administration`, a mint in a `pull_request` job,
      a mint outside `xbuka-app`, and a leftover `mac-dispatch` reference.
- [ ] **AC-2** The four allowlists contain the App's bot login, checked by a test over the workflow
      files (both repos).
- [ ] **AC-3** The runbook section lists the steps of Scope 7 in order, each with its owner and the
      command that checks it.
- [ ] **BC-1** Boundary check: `gh api orgs/Xbuka/installations` shows the App with
      `repository_selection: selected`, exactly the two repos, and exactly the permissions of
      Scope 1.
- [ ] **BC-2** Boundary check: one manual run of a small `App smoke` workflow on agent-harness
      `main` mints a token, opens a draft PR as the bot with a one-line change, sees its required
      checks start, dispatches `doctor` on llm-homelab's `agent-harness (Mac)` and reads its
      `AH_MAC_RESULT` line, then closes the PR and deletes the branch. The run is linked in the PR.
- [ ] **BC-3** Boundary check: if AH-I007-S04 is `done`, the fine-grained token is revoked and
      `gh api repos/Xbuka/agent-harness/environments/mac-dispatch` returns 404. If AH-I007-S04 is
      not `done`, this line records that AH-I007-S04 will mint the App token from the start and
      the token was never created.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I009-S04:$ac " "$d/r.xml" || return 1; done
}
check scripts/app_token_check.test.ts AC-1 AC-2 || exit 1
bun scripts/app_token_check.ts --repo . || exit 1
# LH is a checkout of llm-homelab at the delivery commit
bun scripts/app_token_check.ts --repo "$LH" || exit 1
# AC-3: the runbook section names the rotation and the revocation
grep -q '^## GitHub App' docs/reference/xbuka-org.md || exit 1
sed -n '/^## GitHub App/,/^## /p' docs/reference/xbuka-org.md | grep -qi 'rotate' || exit 1
# BC-1
inst=$(gh api orgs/Xbuka/installations --jq '.installations[] | select(.app_slug == env.APP_SLUG)') || exit 1
echo "$inst" | jq -e '.repository_selection == "selected"' >/dev/null || exit 1
want=$(jq -cS '.app.permissions' docs/reference/xbuka-org.expect.json) || exit 1
[ "$(echo "$inst" | jq -cS .permissions)" = "$want" ] || exit 1
repos=$(gh api "orgs/Xbuka/installations" --jq '.installations[] | select(.app_slug == env.APP_SLUG) | .id' | xargs -I{} gh api "user/installations/{}/repositories" --jq '[.repositories[].name] | sort | join(",")') || exit 1
[ "$repos" = "agent-harness,llm-homelab" ] || exit 1
# BC-2: SMOKE_RUN is the run id recorded in the PR
gh run view "$SMOKE_RUN" -R Xbuka/agent-harness --json conclusion --jq .conclusion | grep -qx success || exit 1
# BC-3: the mac-dispatch environment is gone, or AH-I007-S04 never created it
if grep -q '^state: done' intents/2026-12-22-repo-process-automation/S04-executor-round-actions.spec.md 2>/dev/null; then
  if gh api repos/Xbuka/agent-harness/environments/mac-dispatch >/dev/null 2>&1; then exit 1; fi
else
  sed -n '/^## GitHub App/,/^## /p' docs/reference/xbuka-org.md | grep -q 'mac-dispatch' || exit 1
fi
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud, mac | installation as listed; smoke run green with a Mac result |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I009-S01, AH-I009-S03; needs_mac: true; priority: 3.

- **S03 before the App:** the App meets only rulesets with no bypass for it.
- **AH-I007-S04 (Q3):** this SPEC does not reopen AH-I007's Q5. If AH-I007-S04 is `done` first,
  slice 5 swaps its token; if it is not, AH-I007-S04's executor reads this SPEC's runbook and
  mints the App token from the start (its Q5 answer still names the token; the swap is recorded
  here, not in its text).
- **S02** holds the org variable list; this SPEC adds `XBUKA_APP_ID` and `XBUKA_APP_SLUG` to it.
- **Workflow changes are pushed by a chat session**, since the App has no Workflows permission.

## Size and risk

- Risk class: **critical** (a new identity that can push, merge and start Mac jobs).
- 5 slices, the largest about 260 diff lines with tests.

Touch files:

- `scripts/app_token_check.ts`, `scripts/app_token_check.test.ts`, `tests/fixtures/app_token/`
- `.github/workflows/ci.yml` (allowlist, check step), `.github/workflows/app-smoke.yml`
- `docs/reference/xbuka-org.md`, `docs/reference/xbuka-org.expect.json` (`app.permissions`, `XBUKA_APP_ID`, `XBUKA_APP_SLUG`)
- llm-homelab `.github/workflows/engine.yml`, `engine-mac-gpu.yml`, `cuda-colab.yml` (allowlists),
  `secret-scan.yml` (check step)
- the AH-I007-S04 workflow, when it exists (token source only)
- `intents/2026-12-22-org-migration-xbuka/S04-rounds-github-app.spec.md` (state and closing commit)

## Cost

- None billed. The App is free; tokens are minted per job.

## Risks and rollback

| Risk | What limits it |
|---|---|
| The key leaks from a PR job | minted only in `main`-only environment jobs not triggered by PRs; the check fails otherwise |
| The App gets more than it needs | Scope 1 list checked by BC-1 and per job by `app_token_check.ts` |
| A round merges past a rule | no bypass for the App (S03); AH-I007 Q2 keeps merges all-green |
| A second copy of each PR artifact appears when the publisher changes identity | S05 moves each artifact name to one publisher at once, per SPEC-H80 §4 rule 2 |
| A round cannot push a workflow change | by design; S05 sends those SPECs to a chat session |

Rollback: suspend the App installation; AH-I007's workflows fall back to the token of their own
SPEC, and chat sessions are unaffected.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Chat sessions cannot hold an App key. Does the App sign only the rounds in Actions, with chat sessions acting through your account? | (a) App for Actions rounds only; (b) also give chat sessions the key | (a): the key never leaves GitHub; chat work keeps the trailer the merge rule already reads | (a), taken by default under the owner's standing instruction; architecture decision, the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 1, Out |
| Q3 | Reopen AH-I007's Q5 (fine-grained `mac-dispatch` token) to use the App? | (a) no, swap the token here after the move; (b) reopen AH-I007-S04 | (a): AH-I007 does not wait for the migration | (a), taken by default under the owner's standing instruction; the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 6, Dependencies and order |
