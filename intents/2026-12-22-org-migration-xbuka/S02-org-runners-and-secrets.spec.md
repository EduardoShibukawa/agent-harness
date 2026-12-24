---
kind: spec
id: AH-I009-S02
intent: AH-I009
milestone: O2
title: "Org runners, one runner group and org secrets for both repos"
state: aligned
exec: duet
priority: 3
depends_on: [AH-I009-S01]
needs_mac: true
draft: S02-org-runners-and-secrets.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:38:49Z
  spec_hash: cb7d76d2e099bda1003666da39ae8a9742006f79076da497b4ab6457e214e774
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge" (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: cb7d76d2e099bda1003666da39ae8a9742006f79076da497b4ab6457e214e774
  at: 2026-12-23T01:38:32Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51220140571
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I009-S02 — Org runners, one runner group and org secrets for both repos

> **Draft.** No question blocks: Q4 is a decision taken by default (see the table at the end).
> Nothing here runs until the owner approves this SPEC by id and hash. Registering runners and
> setting secrets are the owner's steps (or the Mac session's, on his go).

## Why

Covers the fourth and fifth done criteria of [AH-I009](INTENT.md). Today each repo would need its
own light runner and its own copy of every shared secret; a change of key means two edits and a
runner per repo means two processes on one Mac. In the org, one light runner and one GPU runner
serve both repos, and each shared secret exists once.

## Current state (evidence)

- `llmh-gpu` is registered in llm-homelab. agent-harness uses it only through llm-homelab's
  `agent-harness (Mac)` workflow.
- `mac-light` is planned per repo (agent-harness #81, llm-homelab #23), switched on by the repo
  variable `MAC_LIGHT_RUNNER=self` (`vars.MAC_LIGHT_RUNNER` in agent-harness `ci.yml` and
  llm-homelab `engine.yml`).
- Every self-hosted job refuses fork PRs: `head.repo.full_name == github.repository` plus a login
  allowlist in `ci.yml`, `engine.yml`, `engine-mac-gpu.yml`, `cuda-colab.yml`;
  `agent-harness-mac.yml` and `llmh-bench.yml` run only on `workflow_dispatch`. Fork PR workflows
  need approval for all external contributors.
- The NVIDIA key is stored as `OPENAI_API_KEY` in the `openai-integration` environment of each
  repo. AH-I007-S03 adds `CLAUDE_CODE_OAUTH_TOKEN` to both repos; AH-I007-S01 may rename the
  model secret in its model config.
- The `vars.` and `secrets.` contexts read org values the same way as repo values; a repo or
  environment value with the same name wins over the org one.
- GitHub's runner-group page says Free organizations can create runner groups, but also says
  additional groups are a Team feature. It says runner groups serve only private repos unless
  public access is allowed. Not tested on Xbuka yet.

## Scope

In:

1. **`org_inventory.ts org --org Xbuka`** (extends S01's script): runner groups with their repo
   access and public-repo flag, org runners by labels, status and group (never names), org secret
   and variable names with their visibility and selected repos, the org's fork-PR approval
   policy, and any repo-level runner or repo-level copy of an org secret left in the two repos.
   `--expect <file>` compares against `docs/reference/xbuka-org.expect.json` and exits 1 on any
   difference.
2. **Expected state,** `docs/reference/xbuka-org.expect.json`: one runner group `xbuka-mac`
   limited to `agent-harness` and `llm-homelab`, public repos allowed (both are public); its
   runners labelled `[self-hosted, macOS, ARM64, llmh-gpu]` and
   `[self-hosted, macOS, ARM64, mac-light]`; no repo-level runner; org secrets for the model key
   (named as AH-I007-S01's model config says, else `OPENAI_API_KEY`) and
   `CLAUDE_CODE_OAUTH_TOKEN`, visible to the two repos only; org variable `MAC_LIGHT_RUNNER`;
   fork-PR approval for all external contributors. If Free does not allow a custom group, the
   expected group is `Default` with the same repo limit.
3. **Self-hosted guard check,** `scripts/selfhosted_guard.ts`: reads every workflow of a repo and
   fails if a job that can run on a self-hosted label is reachable from `pull_request` or
   `pull_request_target` without the same-repo guard. Runs in the same CI step as
   `owner_refs.ts` (S01), so no required check name changes. Org runners widen who could reach
   the Mac; this keeps the guard from drifting in either repo.
4. **Workflows** read the org copies: delete the `secrets:` override only where a repo or
   environment copy would shadow the org one. `environment: openai-integration` stays where it
   is, with no secret of its own.
5. **Runbook** section "Runners and secrets" in `docs/reference/xbuka-org.md`, and llm-homelab
   `docs/ci-self-hosted-runner.md`: create the group, register both runners at org level into it
   with the same labels, then remove the repo-level ones; the GPU lock and the bench guard stay
   as they are (they live on the Mac, not in GitHub); set the org secrets and variable; delete the
   repo copies; set fork-PR approval at the org.

Out:

- The App key and App id (S04: they stay per repo, in a `main`-only environment).
- Changing what a runner job does, its lock or its guard against benches.
- Any change on the Mac beyond re-registration (owner).

## Done when

- [ ] **AC-1** `org_inventory.ts org` builds the expected JSON from recorded org API responses,
      with no runner name or secret value in it, and `--expect` exits 1 on each of: a third repo in
      the group, a repo-level runner left, a repo copy of an org secret, a different fork policy
      (fake `gh`).
- [ ] **AC-2** `selfhosted_guard.ts` passes on both repos' current workflows and fails on a
      fixture job with a self-hosted label, a `pull_request` trigger and no guard.
- [ ] **AC-3** The runbook section and the runner doc list the steps of Scope 5 in order, each
      with its owner and the command that checks it.
- [ ] **BC-1** Boundary check: `org_inventory.ts org --org Xbuka --expect
      docs/reference/xbuka-org.expect.json` exits 0.
- [ ] **BC-2** Boundary check: one `workflow_dispatch` job from each repo runs on each runner
      (`doctor` on `mac-light`, `verify` on `llmh-gpu` through `agent-harness (Mac)`, and one job
      started from agent-harness on `mac-light`), each linked in the PR.
- [ ] **BC-3** Boundary check: a model call in each repo (`Workshop live` in agent-harness, `Spec
      judge` in llm-homelab) succeeds with only the org copy of the model key.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I009-S02:$ac " "$d/r.xml" || return 1; done
}
check scripts/org_inventory.test.ts AC-1 || exit 1
check scripts/selfhosted_guard.test.ts AC-2 || exit 1
bun scripts/selfhosted_guard.ts --repo . || exit 1
# LH is a checkout of llm-homelab at the delivery commit
bun scripts/selfhosted_guard.ts --repo "$LH" || exit 1
# AC-3: the runbook section and the llm-homelab runner doc
grep -q '^## Runners and secrets' docs/reference/xbuka-org.md || exit 1
grep -q 'runnergroup' "$LH/docs/ci-self-hosted-runner.md" || exit 1
# BC-1
bun scripts/org_inventory.ts org --org Xbuka --expect docs/reference/xbuka-org.expect.json || exit 1
# BC-2, BC-3: run ids recorded in the PR
for r in $LIGHT_LH_RUN $GPU_LH_RUN $JUDGE_LH_RUN; do
  gh run view "$r" -R Xbuka/llm-homelab --json conclusion --jq .conclusion | grep -qx success || exit 1
done
for r in $LIGHT_AH_RUN $LIVE_AH_RUN; do
  gh run view "$r" -R Xbuka/agent-harness --json conclusion --jq .conclusion | grep -qx success || exit 1
done
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | mac, cloud | real runs on both org runners from both repos |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I009-S01; needs_mac: true; priority: 3.

- **Light runners:** agent-harness #81 and llm-homelab #23 on `main`. If the light runner was
  never installed per repo, it is installed once, at org level, by this SPEC's runbook.
- **AH-I007-S01** decides the model secret's name. If it is not `done`, this SPEC keeps
  `OPENAI_API_KEY`, and AH-I007-S01 renames the org secret when it lands.
- **Quiet window** before re-registering a runner: no run queued or in progress on it.
- The org reads need an org-admin token; if the session's token gets `unreadable`, the owner
  runs BC-1 with his own `gh` and attaches the output.
- S04 adds its App id variable to the same expected-state file.

## Size and risk

- Risk class: **critical** (changes which repos can reach the owner's Mac).
- 4 slices, the largest about 280 diff lines with tests.

Touch files:

- `scripts/org_inventory.ts`, `scripts/org_inventory.test.ts`
- `scripts/selfhosted_guard.ts`, `scripts/selfhosted_guard.test.ts`
- `tests/fixtures/org_inventory/org/`, `tests/fixtures/selfhosted_guard/`
- `docs/reference/xbuka-org.md`, `docs/reference/xbuka-org.expect.json`
- `.github/workflows/ci.yml`, `.github/workflows/workshop-live.yml` (secret source only)
- llm-homelab `.github/workflows/secret-scan.yml` (guard step), `spec-judge.yml` (secret source
  only), `docs/ci-self-hosted-runner.md`
- `intents/2026-12-22-org-migration-xbuka/S02-org-runners-and-secrets.spec.md` (state and closing
  commit)

## Cost

- Actions minutes: none billed (self-hosted runners and public repos).
- One light runner process instead of two on the Mac.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A fork PR reaches an org runner | group limited to two repos, org fork approval, the guard check in both repos' CI |
| Free plan refuses a custom group | the expected file falls back to `Default` limited to the two repos; BC-1 checks whichever applies |
| A runner stops picking jobs after re-registration | same labels; BC-2 runs one job per runner per repo; repo-level runners are removed only after BC-2 passes for the org ones |
| A shadowing repo copy keeps an old key alive | `--expect` fails on any repo copy of an org secret |
| A light job runs during a bench | the #23 guard, unchanged |

Rollback: register the runners back at repo level and recreate the repo secrets from the S01
inventory names; the workflows read either.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q4 | Where do the shared secrets live? | (a) model key, `CLAUDE_CODE_OAUTH_TOKEN` and `MAC_LIGHT_RUNNER` at org level, visible to the two repos; secrets that can write (App key) per repo in a `main`-only environment; (b) everything at org level; (c) everything per repo | (a): one place for what is shared, and the write key keeps its branch limit, which org secrets cannot have | (a), taken by default under the owner's standing instruction; the owner confirms it when approving | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre, nao me pergunte coisa que não tem haver com blocker real, ou decisões arquiteturais" | Scope 2, Scope 4 |
