---
kind: intent
id: AH-I013
title: "hkit verify --layer all runs the docs contract layer again, link check included"
state: open
priority: 2
requested_at: 2026-12-22
source: "owner request of 2026-12-22 in the chat (daily audit and improvement round: pick one open audit suggestion; anything beyond a mechanical fix becomes a SPEC draft), relayed by the coordinator; drafted by Claude from suggestion N1 of docs/audit/2026-12-23.md"
milestones:
  - id: G1
    title: "The contract layer runs in CI's Verify check"
    specs: [AH-I013-S01]
updated: 2026-12-23
---

# AH-I013 — `hkit verify --layer all` runs the docs contract layer again

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> Comes from the daily audit: [`docs/audit/2026-12-23.md`](../../docs/audit/2026-12-23.md)
> (D2, D3 and suggestion N1) and [`docs/audit/2026-12-22.md`](../../docs/audit/2026-12-22.md)
> (suggestion 1).

## Goal

CI's `Verify` check (`hkit verify --diff --ratchet --layer all`) runs the docs contract layer
(doc chain, AC coverage, task diff and the `HG-DOC-LINK` broken-link gate) on every PR in this
repo, so docs drift fails a check instead of waiting for the next audit.

## For whom

The owner, who reads the docs and the maps as true; agents, which read `AGENTS.md`, the specs
and `docs/INDEX.md` as truth; the audit, which today finds the drift by hand.

## Context

- `crates/hkit-cli/src/layers.rs:111` adopts the contract layer into `all` only when
  `docs/tasks/` exists. SPEC-H79 moved task briefs to `docs/apps/<app>/tasks/`, and
  `docs/tasks/` is gone, so `--layer all` never runs the contract layer here. The contract
  code itself already reads both places (`crates/hkit-cli/src/contract.rs:468-469`).
- The 116 broken links found on 2026-12-22 were fixed by hand (#62); `HG-DOC-LINK` was added
  in #71 but only runs with `--layer contract`.
- `hkit verify --layer contract` on `3922d94` reports two findings the CI cannot see:
  `SPEC-H79` and `SPEC-H80` "has no horizon" (`HG-DOC-CONTRACT-MISSING`); with a horizon
  added (checked locally), the next finding is "has no acs or atrs" for both.
- `SPEC-H79`'s own `delivery_note` already says "risk/docs globs miss docs/apps/*/specs".

## Done when

- [ ] `hkit verify --layer all` runs the contract layer in a repo whose task briefs live under
      `docs/apps/<app>/tasks/`, with a test. (S01)
- [ ] `hkit verify --layer contract` passes on `main` (no finding outside `contract.legacy`). (S01)
- [ ] On a real PR, CI's `Verify` check fails on a planted broken relative link with
      `HG-DOC-LINK` and passes once it is removed. (S01)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Adoption tests | `cargo nextest run -p hkit-cli` (the new and existing adoption tests) | cloud | all pass |
| Contract layer on the tree | `hkit verify --layer contract` | cloud | exit 0 |
| Live gate | CI `Verify` on the SPEC's PR | cloud | red on the planted link, green after |

## Constraints

- No safety invariant gets weaker; fail-closed stays fail-closed.
- The rule for other repos that use `hkit` stays "a repo opts in by carrying task briefs",
  unless the owner answers otherwise (S01 Q1).

## Non-goals

- New contract rules; the layer runs as it is.
- The `status:` frontmatter field (suggestion N2) and the review records (N6).
- Branch protection settings (the owner's).

## Open questions

| # | Question | Blocking | Answer |
|---|---|---|---|
| 1 | Which adoption rule (S01 Q1)? | yes | — |
| 2 | Which horizon for SPEC-H79 and SPEC-H80 (S01 Q2)? | yes | — |
| 3 | Write ACs for SPEC-H79 and SPEC-H80, or skip them as legacy (S01 Q3)? | yes | — |

## SPECs

| SPEC | Title | State | Depends on |
|---|---|---|---|
| [AH-I013-S01](S01-contract-layer-in-all.spec.md) | Contract layer adopted for `docs/apps/*/tasks/` | questions | — |
