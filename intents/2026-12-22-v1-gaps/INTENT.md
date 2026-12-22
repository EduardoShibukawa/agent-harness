---
kind: intent
id: AH-I003
title: "V1 gaps: from tested functions to evidence from real runs"
state: aligning
priority: 2
requested_at: 2026-12-22
source: "owner goal and queue of 2026-12-22 (GOAL2 handoff), drafted by Claude for the owner to confirm"
milestones:
  - id: B1
    title: "Recipes and Definition of Done"
    specs: [AH-I003-S01, AH-I003-S02, AH-I003-S03]
  - id: B2
    title: "Observability"
    specs: [AH-I003-S04, AH-I003-S05]
  - id: B3
    title: "Decisions, outcomes and learning"
    specs: [AH-I003-S06, AH-I003-S07, AH-I003-S08, AH-I003-S09, AH-I003-S10]
  - id: B4
    title: "Auto-merge gates, dry-run"
    specs: [AH-I003-S11]
updated: 2026-12-22
---

# AH-I003 — V1 gaps: from tested functions to evidence from real runs

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, `pause`, secrets rule) and
> [`intents/README.md`](../README.md). **All SPECs here are drafts; the owner approves them one by one.**

## Goal

Finish V1 honestly: each open V1 task is either proven by a real run or stays marked as open, up to the owner gate for low-risk auto-merge.

## For whom

The owner, who decides the V1 milestone on evidence, and the executor.

## Context

- V1 is ADR-H07 to H12 and SPEC-H59 to H66 ([`VISION_AND_MVP.md`](../../VISION_AND_MVP.md)).
- The queue lists these tasks as missing. Reading the code on 2026-12-22 shows a different gap: most have pure functions and tests that cite the AC, but no caller and no real run. The SPECs ask for wiring and evidence, not for a rewrite.
- SPEC-H59, H62 and H65 are `implemented-unverified` and have no SPEC here; the milestone report must say so.

## Done when

- [ ] Every queued task of H60, H61, H63, H64 and H66 has a boundary check that passed (S01 to S11).
- [ ] Metrics and autonomy use recorded evidence only (S04, S08).
- [ ] Auto-merge stays off, with a dry-run plan the owner can read (S11).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Each SPEC | its `Verifier` block and boundary check | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- The `delivery` field of a product spec changes only with evidence, through `mise run spec-status:write`.
- Real GitHub checks are read-only.

## Non-goals

- Enabling L3 or L4.
- New services or dashboards.

## Assumptions

- AH-I002-S04 is done before metrics read run records.

## Open questions

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Does V1 come before V2? `docs/intent.md` leaves this open. | (a) V1 first; (b) both in parallel; (c) V2 first | (a) for work on the same files, with AH-I004-S01 allowed in parallel because it only touches `apps/cavaco` | | |
| Q2 | H59, H62 and H65 are implemented but unverified. What proves them? | (a) one more SPEC for a verification run of the three; (b) accept V1 with them marked unverified | (a), after S01 gives the recipes | | |

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I003-S01](S01-recipe-evidence.spec.md) | Recipes run on real artifacts (H66 T04, T05, T07) | critical | draft | — |
| [AH-I003-S02](S02-ux-recipe.spec.md) | UX recipe with a real page (H66 T06) | high | draft | AH-I003-S01 |
| [AH-I003-S03](S03-dod-gate-real-slice.spec.md) | Definition of Done checked on a real slice (H66 T08) | high | draft | AH-I003-S01 |
| [AH-I003-S04](S04-metrics-from-real-runs.spec.md) | Metrics computed from real runs (H63 T04, T07) | critical (`docs/apps/*/specs/**`) | draft | AH-I003-S03, AH-I002-S04 |
| [AH-I003-S05](S05-evals-on-traces.spec.md) | Failed runs become eval cases on their trace (H63 T05, T06) | high | draft | AH-I003-S04 |
| [AH-I003-S06](S06-decision-records.spec.md) | Append-only decision records bound to hashes (H61 T03) | high | draft | AH-I003-S03 |
| [AH-I003-S07](S07-merge-outcomes.spec.md) | Record the outcome of real merges (H64 T06) | high | draft | AH-I003-S06 |
| [AH-I003-S08](S08-autonomy-from-evidence.spec.md) | Autonomy level decided from measured evidence (H61 T04, H63 T03) | high | draft | AH-I003-S04, AH-I003-S07 |
| [AH-I003-S09](S09-post-merge-learning.spec.md) | A failed merge becomes a learning proposal (H64 T07) | high | draft | AH-I003-S07 |
| [AH-I003-S10](S10-evolution-report.spec.md) | Evolution report linked to runs (H60 T04) | medium | draft | AH-I002-S04 |
| [AH-I003-S11](S11-auto-merge-gates-dry-run.spec.md) | Auto-merge gates in dry-run, up to the L3 owner gate (H64 T05) | high | draft | AH-I003-S08, AH-I003-S09 |
