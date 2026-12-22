---
type: ADR
id: ADR-H13
title: "Claude-Opened PRs Merge After the Rubric Review"
description: "Owner decision of 2026-12-22: PRs opened by Claude merge on their own, at any risk class, once reviewed with the rubric (verdict not Bloqueado), out of draft and with no check failing that does not also fail on main; owner-opened PRs get review and comment only. Supersedes the auto-merge part of ADR-H11 decision 3."
rag_index: false
tags: [adr, auto-merge, review, rubric, intent, risk]
related:
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/review/RUBRIC.md
  - docs/intent.md
created: 2026-12-22T00:00:00Z
updated: 2026-12-22T00:00:00Z
status: Accepted
deciders: [owner]
supersedes: "ADR-H11 decision 3 (auto-merge eligibility), for PRs opened by Claude"
---

# ADR-H13 — Claude-Opened PRs Merge After the Rubric Review

> **Status:** Accepted (2026-12-22, owner). Supersedes the auto-merge eligibility in
> [ADR-H11](ADR-H11-ci-cd-auto-merge-risk-and-learning.md) decision 3 for PRs opened by
> Claude. Everything else in ADR-H11 stands.

## Context

1. Routines and tasks run by Claude open most PRs in this repo. The owner wants that work
   to keep moving without him approving each PR. He reviews work while it moves and
   steers it through [`docs/intent.md`](../intent.md), which every routine and task reads
   first.
2. ADR-H11 decision 3 allowed auto-merge only for `low` risk, only after the W2 targets
   and explicit owner enablement, with a kill switch, rate limits and a 10% human audit;
   `high` and `critical` were never auto-merged.
3. On 2026-12-22 a rubric for PR review was added ([`docs/review/RUBRIC.md`](../review/RUBRIC.md)).
   Every PR gets a review comment with scores, the evidence behind each one, what can be
   deleted and a verdict; the same text is kept in `docs/review/`. That comment is the
   audit trail the owner reads.
4. Asked what may merge without him (all Claude PRs with CI green; only `low`/`medium`;
   or nothing yet), the owner chose the first on 2026-12-22 ("mude o intent").

## Decision

1. **A PR opened by Claude merges on its own**, at any risk class, when all of these hold
   on its current head:
   - it was reviewed with the rubric, the review comment is on the PR for that head SHA,
     and the verdict is not `Bloqueado`;
   - it is not a draft;
   - no check fails, except a check that also fails on `main`.
2. **A PR the owner opens** gets review and a comment only; he merges it.
3. **"Opened by Claude"** means the PR's commits are authored or co-authored by Claude
   and its description carries the Claude Code mark. Every PR shows the owner's GitHub
   account as author, so the account alone cannot tell them apart.
4. **The risk class stays.** `hkit risk` still classifies every PR, the class is stated in
   each review comment and it sets review depth ([SPEC-H65](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md)
   §2.1, §2.4). It no longer blocks the merge of a Claude-opened PR (SPEC-H65 §2.5).
5. **Kill switch and audit.** `pause: true` at the top of `docs/intent.md` stops every
   automatic merge until the owner sets it back to `false`; he narrows the rule by editing
   the intent's Merge section. Routines read the intent before acting. The rubric comment
   on every PR replaces the 10% sampled audit of ADR-H11.
6. **Unchanged from ADR-H11:** PR-based delivery, required checks, the deterministic risk
   floor, revert-first or fix-forward after a failure, post-merge learning, and owner
   confirmation for repository settings. Nothing is pushed to `main` without a PR.

## Consequences

- Positive: Claude's PRs land without waiting for the owner; the review comment keeps a
  readable record per PR; the owner's time goes to direction (the intent) instead of
  approvals.
- Negative/risks: a `critical` change (CI, schemas, `AGENTS.md`, specs, core) can merge
  without a human reading it first; the reviewer is often the same model family as the
  author, which weakens independence ([Zheng et al., 2023](https://arxiv.org/abs/2306.05685)
  on LLM-judge bias); the "fails on `main` too" exception can let a PR merge while
  `main` is red, which [DORA](https://dora.dev/capabilities/continuous-integration/) says
  to fix first.
- Mitigations: the `Bloqueado` verdict (weakened or skipped test, masked warning, secret,
  CI red caused by the PR) stops the merge; the risk class and the "what can be deleted"
  questions are in every comment; revert-first after a failure; the owner can narrow the
  rule in the intent at any time.

## Alternatives considered

- **Only `low` and `medium` merge on their own; `critical`/`high` wait for the owner:**
  closer to ADR-H11; not chosen by the owner on 2026-12-22.
- **No automatic merge yet, review only:** not chosen by the owner on 2026-12-22.
