---
kind: spec
id: AH-I009-S03
intent: AH-I009
milestone: O1
title: "Rulesets on main with the same required checks, admins included"
state: aligned
exec: duet
priority: 3
depends_on: [AH-I009-S01]
needs_mac: false
draft: S03-rulesets.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:56Z
  spec_hash: a06903b3e5d4a580f533c104e1191b984ea37c7d9b1ca924a93ccc1bb98ace4a
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: a06903b3e5d4a580f533c104e1191b984ea37c7d9b1ca924a93ccc1bb98ace4a
  at: 2026-12-23T01:40:40Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51220353548
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I009-S03 — Rulesets on main with the same required checks, admins included

> **Draft.** No question blocks: Q5 is a decision taken by default (see the table at the end).
> Nothing here runs until the owner approves this SPEC by id and hash. Creating rulesets and
> removing the classic protection are the owner's steps.

## Why

Covers the third done criterion of [AH-I009](INTENT.md). Classic protection with admins not
enforced lets anything acting as the owner skip the rules. Rulesets kept as files in the repo
make the rules reviewable, apply to admins, and name exactly who may bypass and how. The App of
S04 needs this first, so it never merges past a rule.

## Current state (evidence)

- agent-harness `main` requires `Test (test-all)`, `Workshop (format + compile + test)`,
  `Verify (hkit verify --diff --ratchet --layer all)`, `Lint (fmt + clippy)` and
  `Sandbox (real-branch denial suite + receipt)`; llm-homelab `main` requires
  `Secret Scan (gitleaks)`. Both through classic protection, `enforce_admins: false`, no rulesets
  (API reads, 2026-12-22).
- The merge rule in `docs/intent.md` lets Claude merge when no check fails "unless it fails on
  `main` too", which today means merging as the owner past a red required check. AH-I007 Q2
  (answered 2026-12-22) keeps Actions to all-green merges and sends a check red on `main` to the
  owner.
- Both repos: strict (up to date) checks on, force pushes and deletion blocked, linear history off.
  llm-homelab requires a PR with 0 approvals; agent-harness does not require a PR (API reads,
  2026-12-22). S01's before snapshot records all of it.

## Scope

In:

1. **Ruleset files,** `.github/rulesets/main.json` in each repo, in GitHub's ruleset import
   format: target `~DEFAULT_BRANCH`; rules: pull request required with 0 approvals (llm-homelab requires a PR today and agent-harness does not; `docs/intent.md` already forbids direct pushes to `main`, so both get the rule),
   required status checks with exactly the names and strict flag of S01's before snapshot,
   non-fast-forward blocked, deletion blocked; bypass: the organization admin role in
   `pull_request` mode only; no App, team or user bypass.
2. **`scripts/rulesets_check.ts`:** `--repo <owner/name> --file <path> --snapshot <before.json>`
   exits 1 when the file's required check names or strict flag differ from the snapshot, when
   the live ruleset differs from the file (rules, conditions, bypass list), or when classic
   protection still exists on `main`. Offline mode (`--offline`) checks only file against
   snapshot, for CI tests.
3. **Runbook** section "Rulesets" in `docs/reference/xbuka-org.md`: import each file in the repo's
   ruleset settings, confirm a test PR shows the same required checks, then delete the classic
   protection. Any later change to a ruleset goes through its file in a PR first.

Out:

- New required checks or renamed jobs (a check name change belongs to the SPEC that renames it).
- Rules on other branches, tag rules, merge queue.
- The App's own permissions (S04).

## Done when

- [ ] **AC-1** `rulesets_check.ts --offline` passes on both repos' files against recorded
      snapshots and fails on a missing check name, an extra check name, a changed strict flag and
      a bypass actor other than the org admin role in `pull_request` mode (fixtures).
- [ ] **AC-2** The live mode compares the file with a recorded `GET rulesets/{id}` response and
      fails on a drift in rules, conditions or bypass, and on a `200` from the classic protection
      endpoint (fake `gh`).
- [ ] **AC-3** The runbook section lists the steps of Scope 3 in order, each with its owner and
      the command that checks it.
- [ ] **BC-1** Boundary check: `rulesets_check.ts` in live mode exits 0 for both repos after the
      owner's import and the classic protection is gone.
- [ ] **BC-2** Boundary check: the first PR in each repo after BC-1 shows every required check from
      the file and merges only once they are green; the PR is linked here.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I009-S03:$ac " "$d/r.xml" || return 1; done
}
check scripts/rulesets_check.test.ts AC-1 AC-2 || exit 1
# AC-3: the runbook section, with the import before the deletion of classic protection
grep -q '^## Rulesets' docs/reference/xbuka-org.md || exit 1
sed -n '/^## Rulesets/,/^## /p' docs/reference/xbuka-org.md | grep -qi 'import' || exit 1
# BC-1: BEFORE_AH and BEFORE_LH are S01's before snapshots; LH is a checkout of llm-homelab
bun scripts/rulesets_check.ts --repo Xbuka/agent-harness --file .github/rulesets/main.json --snapshot "$BEFORE_AH" || exit 1
bun scripts/rulesets_check.ts --repo Xbuka/llm-homelab --file "$LH/.github/rulesets/main.json" --snapshot "$BEFORE_LH" || exit 1
# BC-2: PR_AH and PR_LH are the first PR numbers after BC-1, recorded in the PR
for p in "Xbuka/agent-harness $PR_AH" "Xbuka/llm-homelab $PR_LH"; do
  set -- $p
  gh api "repos/$1/pulls/$2" --jq .merged | grep -qx true || exit 1
done
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud (API reads) | live rulesets match the files; first PRs merged green |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I009-S01; needs_mac: false; priority: 3.

- S01's before snapshots are the source of the check names.
- The ruleset is imported before the classic protection is removed, so `main` is never
  unprotected.
- S04 starts after BC-1, so the App never meets the old rules.

## Size and risk

- Risk class: **high** (changes who can merge into `main`).
- 3 slices, the largest about 220 diff lines with tests.

Touch files:

- `.github/rulesets/main.json`
- `scripts/rulesets_check.ts`, `scripts/rulesets_check.test.ts`
- `tests/fixtures/rulesets/`
- `docs/reference/xbuka-org.md`
- llm-homelab `.github/rulesets/main.json`
- `intents/2026-12-22-org-migration-xbuka/S03-rulesets.spec.md` (state and closing commit)

## Cost

- None billed. Owner time: two imports and two deletions in the settings.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A check name differs and every PR waits forever | names copied from the snapshot and compared in CI and live |
| `main` unprotected between steps | import first, delete classic protection after BC-1's first half |
| A chat session can no longer merge past a check red on `main` too | the org admin bypass in `pull_request` mode keeps today's merge rule for sessions acting as the owner |
| The App gets a bypass by accident | the check fails on any bypass actor but the org admin role |

Rollback: disable the ruleset and recreate the classic protection from S01's snapshot.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q5 | Who may bypass the rulesets? | (a) nobody; (b) the org admin role, only through a PR; (c) the org admin role and the App | (b): the App never bypasses; you keep the emergency path and today's merge rule for sessions acting as you | (b), taken by default under the owner's standing instruction; the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 1 |
