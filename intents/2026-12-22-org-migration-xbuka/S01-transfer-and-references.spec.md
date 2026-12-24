---
kind: spec
id: AH-I009-S01
intent: AH-I009
milestone: O1
title: "Inventory, transfer both repos and rename the owner references"
state: aligned
exec: duet
priority: 3
depends_on: [AH-I006-S01]
needs_mac: false
draft: S01-transfer-and-references.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 085e4cd4ed1a5d9b819340090c11e68fbc51e32dd7fa242cf8a77b91c8002e79
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 085e4cd4ed1a5d9b819340090c11e68fbc51e32dd7fa242cf8a77b91c8002e79
  at: 2026-12-23T01:37:14Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51219672501
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I009-S01 — Inventory, transfer both repos and rename the owner references

> **Draft.** No question blocks: Q6 is a decision taken by default (see the table at the end).
> Nothing here runs until the owner approves this SPEC by id and hash, and the transfer itself
> is the owner's step.

## Why

Covers the first two done criteria of [AH-I009](INTENT.md). A transfer is one click for the
owner, but what moves with it is only partly documented, and both repos name their owner in
workflows that check out the other repo. A before/after inventory and one reference sweep turn
the click into a checked step.

## Current state (evidence)

- Both repos are public, under the owner's personal account, with `main` protected by classic
  branch protection (agent-harness: five required checks; llm-homelab: `Secret Scan (gitleaks)`),
  admins not enforced, no rulesets.
- GitHub's transfer page (read 2026-12-22) says issues, PRs, wiki, stars, webhooks, secrets and
  deploy keys move, and web links and git remotes redirect. It does not say what happens to
  variables, environments, branch protection, rulesets, self-hosted runners or App installations.
- `EduardoShibukawa/agent-harness` is hard-coded in llm-homelab `agent-harness-mac.yml` (a
  `git ls-remote` and a `repository:` checkout) and `spec-judge.yml` (`repository:` checkout).
  The owner's login, without a slash, is in the self-hosted allowlists of four workflows; it stays
  valid after the move.
- About 70 files in agent-harness and 45 in llm-homelab contain `EduardoShibukawa`. Most are dated
  records (reviews, reports, audits) or SPEC files; a smaller set are live instructions (AGENTS.md,
  `intents/README.md`, `intents/EXECUTOR.md`, runner docs).
- Approved SPEC files (AH-I001-S01, AH-I006-S01) contain the old owner in links. Editing them
  changes `spec_hash` and drops the approval.

## Scope

In:

1. **`scripts/org_inventory.ts`** (agent-harness). `snapshot --repo <owner/name>` writes a JSON of
   names and settings only, never values: secret names (repo and per environment), variable
   names, environments with their branch policies, required checks and protection flags,
   rulesets, webhook count and events (never URLs), self-hosted runner labels and status (never
   names), Actions fork-PR approval policy. `diff <before.json> <after.json>` prints every item
   that is missing or changed after, and exits 1 if any is. The token comes from `GH_TOKEN`; an
   endpoint the token cannot read is listed as `unreadable`, never skipped.
2. **Owner-reference check**, `scripts/owner_refs.ts`: fails when `EduardoShibukawa/agent-harness`
   or `EduardoShibukawa/llm-homelab` (any case) appears in a tracked file outside the excluded
   paths: `intents/**/S*.spec.md`, `intents/**/S*.draft.md`, `intents/**/LOG.md`, `docs/review/`,
   `docs/reports/`, `docs/reviews/`, `docs/handoff*/`, and dated audit files. It runs as a step
   in an existing required job of each repo (agent-harness `Lint (fmt + clippy)`; llm-homelab
   `Secret Scan (gitleaks)`), so no required check name changes. llm-homelab runs it from the
   agent-harness checkout it already makes, or from a copy if that job has none.
3. **Reference sweep:** every live reference in both repos moves to `Xbuka/agent-harness` and
   `Xbuka/llm-homelab`: workflows, scripts, AGENTS.md, READMEs, `intents/README.md`,
   `intents/EXECUTOR.md`, `docs/intent.md`, `docs/INTENT.md`, runner docs. One PR per repo,
   prepared before the transfer and merged right after it (before the transfer, `Xbuka/...` does
   not resolve).
4. **Runbook,** `docs/reference/xbuka-org.md` (agent-harness), section "Transfer": the start
   gate, the quiet-window check, `pause: true` in both intents, the before snapshot, the owner's
   transfer of each repo keeping its name, the after snapshot and diff, merging the two sweep PRs,
   recreating what the diff lists, `pause: false`. The other SPECs add their sections.

Out:

- Runners, org secrets and variables (S02); rulesets (S03); the App (S04); the merge rule and
  Duet settings (S05).
- Editing approved or done SPEC files, dated records, or PR and issue bodies.
- Installing the Claude GitHub App and the claude.ai GitHub connection on Xbuka (owner; listed
  in the runbook as a step before `pause: false`).

## Done when

- [ ] **AC-1** `org_inventory.ts snapshot` builds the expected JSON from recorded API responses
      for both repos, with no secret value, webhook URL or runner name in the output, and marks a
      403 endpoint `unreadable` (tests with a fake `gh`).
- [ ] **AC-2** `org_inventory.ts diff` exits 0 on equal snapshots and 1 with one line per item on a
      missing environment, variable, required check or runner label (fixtures).
- [ ] **AC-3** `owner_refs.ts` exits 1 on a planted reference in a live file, 0 on the same text in
      each excluded path, and is called by the named step in both repos' workflows.
- [ ] **AC-4** The runbook's "Transfer" section lists the steps of Scope 4 in order, each with its
      owner (owner, session) and the command that checks it.
- [ ] **BC-1** Boundary check: `gh api repos/Xbuka/agent-harness` and `repos/Xbuka/llm-homelab`
      return the same repository ids as before the move, and the old API paths redirect to them.
- [ ] **BC-2** Boundary check: the before/after `diff` of each repo exits 0, or every item it
      lists is recreated by the owner and a second `diff` exits 0. Both snapshots and diffs are in
      the PR's `Verification` artifact.
- [ ] **BC-3** Boundary check: after the sweep PRs merge, `owner_refs.ts` passes on `main` of both
      repos, and the first PR opened after the move gets every required check green.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I009-S01:$ac " "$d/r.xml" || return 1; done
}
check scripts/org_inventory.test.ts AC-1 AC-2 || exit 1
check scripts/owner_refs.test.ts AC-3 || exit 1
# AC-3: the check is wired into both repos (LH is a checkout of llm-homelab at the delivery commit)
grep -q 'owner_refs.ts' .github/workflows/ci.yml || exit 1
grep -q 'owner_refs.ts' "$LH/.github/workflows/secret-scan.yml" || exit 1
# AC-4: the runbook section and its steps
grep -q '^## Transfer' docs/reference/xbuka-org.md || exit 1
for step in 'pause: true' 'quiet window' 'snapshot' 'diff' 'pause: false'; do
  sed -n '/^## Transfer/,/^## /p' docs/reference/xbuka-org.md | grep -qi "$step" || exit 1
done
# BC-1
for r in agent-harness llm-homelab; do
  new=$(gh api "repos/Xbuka/$r" --jq .id) || exit 1
  old=$(gh api "repos/EduardoShibukawa/$r" --jq .id) || exit 1
  [ "$new" = "$old" ] || exit 1
done
# BC-2: BEFORE_* and AFTER_* are the snapshot files attached to the PR
bun scripts/org_inventory.ts diff "$BEFORE_AH" "$AFTER_AH" || exit 1
bun scripts/org_inventory.ts diff "$BEFORE_LH" "$AFTER_LH" || exit 1
# BC-3: the check passes on main of both repos, and the first PR after the move merged green
bun scripts/owner_refs.ts --repo . || exit 1
bun scripts/owner_refs.ts --repo "$LH" || exit 1
for p in "agent-harness $FIRST_PR_AH" "llm-homelab $FIRST_PR_LH"; do
  set -- $p
  gh api "repos/Xbuka/$1/pulls/$2" --jq .merged | grep -qx true || exit 1
done
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud (API reads) | ids match, diffs empty, first PR green |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I006-S01; needs_mac: false; priority: 3.

- **Start gate (from the INTENT):** AH-I006-S01 `done` on agent-harness `main`, and at least one
  of LH-I001-S02..S05 `running` or `done`. Slices 1 to 3 (code, check, runbook) may start before
  the gate; the transfer and the sweep merges wait for it.
- **Quiet window:** no `in_progress` or `queued` run in either repo, checked by the Actions API
  right before each transfer. Never during a bench.
- **Token:** the snapshot needs a token that can read repo settings, secrets and runners. If the
  session's token gets `unreadable` on those, the owner (or the Mac session on his go) runs the
  two snapshot commands with his own `gh` and attaches the files.
- S02, S03 and S04 start after BC-1.

## Size and risk

- Risk class: **critical** (edits workflows in both repos and changes where every link points).
- 4 slices, the largest about 300 diff lines with tests; the sweep is mechanical.

Touch files:

- `scripts/org_inventory.ts`, `scripts/org_inventory.test.ts`
- `scripts/owner_refs.ts`, `scripts/owner_refs.test.ts`
- `tests/fixtures/org_inventory/` (recorded API JSON, values removed)
- `.github/workflows/ci.yml` (one step in `Lint (fmt + clippy)`)
- `docs/reference/xbuka-org.md`
- live files with the old owner (AGENTS.md, `intents/README.md`, `intents/EXECUTOR.md`,
  `docs/intent.md`, others found by `owner_refs.ts`)
- llm-homelab `.github/workflows/secret-scan.yml`, `agent-harness-mac.yml`, `spec-judge.yml`,
  live docs found by the check
- `intents/2026-12-22-org-migration-xbuka/S01-transfer-and-references.spec.md` (state and closing
  commit)

## Cost

- Actions minutes: none billed (public repos).
- Owner time: two transfers, the quiet-window wait, and recreating what the diff lists.

## Risks and rollback

| Risk | What limits it |
|---|---|
| The sweep merges before the transfer and checkouts of `Xbuka/...` fail | the sweep PRs stay draft until BC-1 passes |
| An environment, variable or protection rule does not move | the after `diff`; `pause` stays `true` until it is empty |
| A link in an approved SPEC breaks | GitHub redirects; the check excludes SPEC files; nobody creates a repo with the old names |
| The inventory leaks a value | the script reads names only and the tests assert no value, URL or runner name in the output |
| A run is cut by the transfer | quiet window checked by API right before each transfer |

Rollback: the owner can transfer a repo back to the personal account the same way; the sweep PRs
revert with one commit each.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q6 | Keep the repo names under Xbuka? | (a) same names; (b) new names | (a): every redirect and check keeps working | (a), taken by default under the owner's standing instruction; the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 3, Scope 4 |
