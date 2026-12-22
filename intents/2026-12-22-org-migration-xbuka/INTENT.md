---
kind: intent
id: AH-I009
title: "Move agent-harness and llm-homelab to the Xbuka organization"
state: open
priority: 3
requested_at: 2026-12-22
source: "owner decision of 2026-12-22 in the chat (relayed by the coordinator), drafted by Claude for the owner to confirm"
milestones:
  - id: O1
    title: "Both repos live under Xbuka with the same checks, settings and history"
    specs: [AH-I009-S01, AH-I009-S03]
  - id: O2
    title: "One light runner, one GPU runner and one set of secrets serve both repos"
    specs: [AH-I009-S02]
  - id: O3
    title: "A GitHub App is the identity of the rounds that run in Actions"
    specs: [AH-I009-S04, AH-I009-S05]
updated: 2026-12-22
---

# AH-I009 — Move agent-harness and llm-homelab to the Xbuka organization

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> **No SPEC here is written or approved yet; only the owner approves a SPEC.** This INTENT
> covers both repos; each SPEC that touches llm-homelab delivers one PR there too. Nothing in
> it transfers a repo or changes an org, runner, secret or App until its SPEC is approved and
> the owner gives the go for that step.

## Goal

The owner created the GitHub organization **Xbuka** (Free plan) on 2026-12-22 and decided to
move both repos there once the SPEC judge and M2b are running. After the move:

- one light runner and one GPU runner on the owner's Mac serve both repos, instead of one light
  runner per repo;
- the shared secrets and variables (the NVIDIA API key, `CLAUDE_CODE_OAUTH_TOKEN`,
  `MAC_LIGHT_RUNNER`) are set once, in the org;
- a GitHub App owned by Xbuka is the identity of the rounds that run in Actions (PRs, commits,
  merges, Mac dispatches), replacing merges through the owner's admin account and the
  fine-grained `mac-dispatch` token planned in AH-I007.

## For whom

The owner, who keeps one place for runners, secrets and repo rules and stops lending his account
to automation; the rounds of AH-I007, which get a scoped identity; and anyone reading a PR, who
can tell a bot's work from the owner's.

## Context

- Both repos are public and belong to the owner's personal account. Public repos keep free
  GitHub-hosted minutes and rulesets on the Free plan.
- **Runners:** the GPU runner (`llmh-gpu`) is registered in llm-homelab; agent-harness reaches it
  through llm-homelab's `agent-harness (Mac)` workflow. The light runner (`mac-light`, switched on
  by the repo variable `MAC_LIGHT_RUNNER=self`) is planned once per repo (agent-harness #81,
  llm-homelab #23). Every self-hosted job refuses fork PRs with a guard on
  `head.repo.full_name == github.repository` and a login allowlist
  (`["EduardoShibukawa", "claude[bot]"]` in `ci.yml`, `engine.yml`, `engine-mac-gpu.yml`,
  `cuda-colab.yml`). Fork PRs need approval for all external contributors.
- **Secrets:** the NVIDIA key lives as `OPENAI_API_KEY` in the `openai-integration` environment of
  each repo (`workshop-live.yml`, llm-homelab `spec-judge.yml`). AH-I007 adds
  `CLAUDE_CODE_OAUTH_TOKEN` to both repos (S03) and a `mac-dispatch` environment with a
  fine-grained token in agent-harness (S04, Q5 answered 2026-12-22).
- **Rules:** agent-harness `main` requires five checks (`Test (test-all)`, `Workshop (format +
  compile + test)`, `Verify (hkit verify --diff --ratchet --layer all)`, `Lint (fmt + clippy)`,
  `Sandbox (real-branch denial suite + receipt)`); llm-homelab requires `Secret Scan (gitleaks)`.
  Both are classic branch protection with admins not enforced; no rulesets exist.
- **Identity today:** every PR shows the owner's account. The merge rule in `docs/intent.md` and
  ADR-H13 define "opened by Claude" by the Claude co-author trailer and the Claude Code mark,
  because GitHub alone cannot tell them apart.
- **Names:** `EduardoShibukawa/` appears in workflows (`agent-harness-mac.yml`,
  `spec-judge.yml`, the allowlists), in about 70 files of agent-harness and 45 of llm-homelab,
  and in the Duet project's repo list.
- **Transfer facts (GitHub docs, read 2026-12-22):** issues, PRs, wiki, stars, webhooks, secrets
  and deploy keys move with the repo; links and git remotes redirect to the new place. The page
  does not say what happens to variables, environments, branch protection, rulesets,
  self-hosted runners or App installations, so S01 records them before and after.

## Done when

- [ ] Both repos are at `Xbuka/agent-harness` and `Xbuka/llm-homelab`, with every issue, PR and
      tag, and old URLs and remotes redirecting (S01).
- [ ] No workflow, script or doc outside approved or done SPEC files names `EduardoShibukawa/` as
      a repo owner, and a CI check fails if one comes back (S01).
- [ ] `main` in each repo has a ruleset with the same required check names as before the move,
      applied to admins too, and the first PR after the move merges only through it (S03).
- [ ] One light runner and one GPU runner, registered in the org and limited to the two repos,
      run jobs from both repos; no repo-level runner is left; a fork PR job never lands on them
      (S02).
- [ ] The NVIDIA key, `CLAUDE_CODE_OAUTH_TOKEN` and `MAC_LIGHT_RUNNER` are set once in the org and
      every workflow that used a repo copy reads the org one; the repo copies are deleted (S02).
- [ ] A GitHub App owned by Xbuka, installed only on the two repos, with the permissions listed
      in S04 and no more, opens, pushes, merges and dispatches for the Actions rounds; the
      `mac-dispatch` fine-grained token is revoked (S04).
- [ ] The process docs and the merge rule say which identity each kind of round uses, and the
      Duet project points at the Xbuka repos (S05; the Duet part is the coordinator's).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Start gate | AH-I006-S01 `state: done` on agent-harness `main`; at least one of LH-I001-S02..S05 `running` or `done` in llm-homelab | cloud (file reads) | both true before S01's transfer step |
| Quiet window | no `in_progress` or `queued` run on either repo when a repo is transferred or a runner is re-registered | cloud (Actions API) | zero runs; never during a bench |
| Each SPEC | its `Verifier` block and boundary checks | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- **Not in the middle of work:** no transfer and no runner change while a bench, a GPU gate or a
  SPEC round runs. The owner sets `pause: true` in both intents for the transfer window and back
  to `false` after S01's checks pass.
- **Approved SPEC files are not edited** to rename the owner: a changed text changes
  `spec_hash` and drops the approval. Redirects keep their links working; only references
  outside SPEC files change. Closing a SPEC (`state: done`) stays allowed as today.
- **Same check names:** the required check names stay exactly as they are, so open PRs and the
  merge rule keep working.
- **Forks stay out:** fork approval stays at all external contributors (set at the org), runner
  groups allow only the two repos, and every self-hosted job keeps its same-repo guard.
- **Least privilege:** the App gets only the permissions S04 lists, is installed only on the two
  repos, and its private key lives in an environment limited to `main`.
- **Owner steps stay owner steps:** transferring repos, creating the App, setting secrets,
  installing apps on the org, changing repo or org settings and anything on the Mac are the
  owner's (or a Mac session's on his go). SPECs list them and never do them.
- Public repos: no secrets, addresses, machine names, ports or home paths in any file, artifact or
  job log (the runner's `Machine name` line is the owner's recorded exception).
- Repo text in English; owner quotes stay verbatim.

## Non-goals

- Making the repos private or moving to a paid plan.
- Changing the rubric, the risk classes, `spec_hash` or who approves a SPEC.
- Chat routines, Slack and the Duet coordinator's own settings (Duet layer; the coordinator
  changes them directly and reports).
- Giving the chat sessions an App key: they keep acting through the owner's GitHub connection
  (see Q1).

## Assumptions

- The Free plan lets Xbuka create a runner group that allows public repos and is limited to
  selected repos, and lets org secrets reach public repos. GitHub's runner-group page says Free
  organizations can create groups but is not consistent about it; S02's first check proves it,
  and if it fails, runners stay in the Default group limited to the two repos.
- Repository secrets move with the repo (the transfer page says so); environments, variables,
  branch protection and repo-level runners may not. S01 inventories them before and after.
- GitHub Actions and `actions/checkout` follow the transfer redirect, so a missed
  `EduardoShibukawa/` reference fails late, not at once. S01's check closes that gap.
- Nobody creates a new repo named `agent-harness` or `llm-homelab` in the owner's personal
  account: that would break the redirects.

## Open questions

The SPECs are not written yet. Each question will move into the SPEC it blocks, because the
executor reads only the SPEC.

| # | Question | Blocking | Recommendation |
|---|---|---|---|
| Q1 | Chat sessions in Duet cannot hold an App's private key. Is it fine that the App signs only the rounds that run in Actions (AH-I007 S03/S04) and chat sessions keep acting through your account? | yes (S04, S05) | yes: the key never leaves GitHub; chat work keeps the Claude trailer the merge rule already reads |
| Q2 | With the App, the merge rule can tell a bot PR by its author. Should "opened by Claude" also count PRs authored by the App, keeping the trailer rule for chat sessions? | yes (S05; it edits the merge rule) | yes, both: App author or Claude trailer plus Claude Code mark |
| Q3 | AH-I007-S04 chose a fine-grained `mac-dispatch` token (Q5). Reopen it to use the App? | no | no: AH-I007 keeps its answer; S04 here swaps the token for the App token after the move and revokes it, so AH-I007 does not wait for the migration |
| Q4 | Secrets that can write (the App key) at org level or per repo? | no | per repo, in a `main`-only environment; model keys and `MAC_LIGHT_RUNNER` at org level, visible only to the two repos |
| Q5 | Does the owner keep a bypass on the new rulesets? | no | no bypass for the App; the org admin role may bypass only through a PR, for emergencies |
| Q6 | Keep the repo names under Xbuka? | no | yes, same names |

## SPECs (proposed, not written)

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| AH-I009-S01 | Inventory, transfer and rename references (both repos) | critical | — | start gate |
| AH-I009-S02 | Org runners, runner group and org secrets | critical | — | S01 |
| AH-I009-S03 | Rulesets with the same required checks | high | — | S01 |
| AH-I009-S04 | GitHub App with minimal permissions; revoke the `mac-dispatch` token | critical | — | S01, S03, AH-I007-S04 |
| AH-I009-S05 | Rounds and merge rule under the org identity | high | — | S04 |

What each covers:

- **S01:** a before/after inventory of secrets, variables, environments, runners, branch
  protection, webhooks and App installations; the owner's transfer of both repos in the quiet
  window; updating `EduardoShibukawa/` in workflows, scripts and docs outside SPEC files; a CI
  check against the old owner name; the Claude GitHub App installed on Xbuka (owner).
- **S02:** a runner group allowing only the two repos; the light and GPU runners re-registered
  at org level (same labels, same GPU lock and bench guard) and the repo-level ones removed;
  org secrets and `MAC_LIGHT_RUNNER`; fork approval for all external contributors set at the org;
  workflows read the org copies.
- **S03:** classic protection recreated as rulesets on each `main`, same check names, admins
  included, bypass as Q5 decides.
- **S04:** an App owned by Xbuka with only: contents write, pull requests write, workflows read,
  checks and statuses read, actions write on llm-homelab (Mac dispatch), metadata read; token
  minted per job with `actions/create-github-app-token`; the App's bot login added to the
  self-hosted allowlists; the `mac-dispatch` token revoked.
- **S05:** EXECUTOR.md, `docs/intent.md` (merge rule, after Q2) and ADR-H13 name the identity
  of each round; AH-I007's workflows switch to the App token. The Duet repo list and chat
  routines follow, done by the coordinator.

## Risks

| Risk | Mitigation |
|---|---|
| A required check name changes and every PR waits forever | S03 copies the names from the current protection via the API and compares them after |
| Links in PRs, issues and approved SPECs break | GitHub redirects; approved SPEC files are never edited; no repo with the old names is created |
| A missed `EduardoShibukawa/` reference fails late | S01's CI check; the allowlists and `repository:` lines are fixed in the same PR |
| Runners stop picking jobs after the move | re-registration in the quiet window; S02's boundary check runs one job per runner per repo |
| A bench or GPU gate runs during the move | start gate plus quiet window; `pause: true` while it lasts |
| Org runners reached by a fork PR | runner group limited to two repos, org fork approval, same-repo guards kept |
| The App gets more than it needs | permissions listed in S04 and checked against the installation API |
| An environment or variable does not move | S01's before/after inventory; the owner recreates what is missing before `pause: false` |
