---
kind: intent
id: AH-I005
title: "V3: the first hypothesis loop on our own data"
state: aligning
priority: 4
requested_at: 2026-12-22
source: "owner goal and queue of 2026-12-22 (GOAL2 handoff), drafted by Claude for the owner to confirm"
milestones:
  - id: D1
    title: "First measured hypothesis"
    specs: [AH-I005-S01, AH-I005-S02]
updated: 2026-12-22
---

# AH-I005 — V3: the first hypothesis loop on our own data

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, `pause`, secrets rule) and
> [`intents/README.md`](../README.md). **All SPECs here are drafts; the owner approves them one by one.**

## Goal

Run one complete improvement loop on real records: hypothesis, baseline, A/B, decision. Its value is the loop, whatever the result.

## For whom

The owner, who promotes or drops the change.

## Context

- V3 in [`VISION_AND_MVP.md`](../../VISION_AND_MVP.md): each version needs a written hypothesis, a baseline, a target, a guardrail and an A/B result.
- Candidate hypotheses are item 12 of [`docs/vision/open-items.md`](../../docs/vision/open-items.md).
- The loop needs AH-I002, not all of V2, so it can start early; the Ideal Vision still needs V2 verified.

## Done when

- [ ] Self-improvement reports real runs by id (S01).
- [ ] One hypothesis has a verdict computed from at least 30 records, and the owner's decision is written down (S02).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Each SPEC | its `Verifier` block and boundary check | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- No edit of thresholds, core or CI by the loop.
- The owner records every promotion.

## Non-goals

- A second hypothesis; LoRA; auto-promotion.

## Assumptions

- The local model fails some first turns on the frozen tasks; if it does not, the tasks are too easy and must be replaced before the A/B.

## Open questions

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | How should the Medallion and dream path reach agent sessions? The Bronze jail refuses to run inside another sandbox. | (a) you run it once by hand; (b) a new SPEC: accept an outer sandbox that is proven to deny Bronze writes; (c) a scheduled job that you own | (a) now and (b) as a later SPEC; neither blocks this INTENT | | |

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I005-S01](S01-learning-loop-input.spec.md) | Self-improvement reads our real runs | high | draft | AH-I002-S04 |
| [AH-I005-S02](S02-first-hypothesis-failing-names.spec.md) | First hypothesis: naming the failing checks saves turns | high | draft | AH-I005-S01, AH-I002-S01, AH-I002-S05 |
