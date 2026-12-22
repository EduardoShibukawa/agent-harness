---
kind: intent
id: AH-I002
title: "Dogfood reliability: runs that fail loudly, recover and leave a record"
state: aligning
priority: 1
requested_at: 2026-12-22
source: "owner goal and queue of 2026-12-22 (GOAL2 handoff), drafted by Claude for the owner to confirm"
milestones:
  - id: A1
    title: "Trustworthy verification"
    specs: [AH-I002-S01, AH-I002-S02]
  - id: A2
    title: "Goal loop that explains, records and recovers"
    specs: [AH-I002-S03, AH-I002-S04, AH-I002-S05]
  - id: A3
    title: "Answers and judge"
    specs: [AH-I002-S06, AH-I002-S07, AH-I002-S08]
  - id: A4
    title: "Ratchet and install"
    specs: [AH-I002-S09, AH-I002-S10]
updated: 2026-12-22
---

# AH-I002 — Dogfood reliability: runs that fail loudly, recover and leave a record

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, `pause`, secrets rule) and
> [`intents/README.md`](../README.md). **All SPECs here are drafts; the owner approves them one by one.**

## Goal

Make our own goal loop and gates reliable enough to implement the next milestones: every failure is named, runs recover from a dead provider, and each run leaves a record.

## For whom

The executor and the workers that run approved SPECs, and the owner who reads the result.

## Context

- MVP is verified (`docs/reports/2026-12-20-mvp-exit-dogfood.md`, PR #59).
- The overnight dogfood is analysed in `docs/reports/2026-12-23-dogfood-analysis.md` and in item 12 of [`docs/vision/open-items.md`](../../docs/vision/open-items.md).
- [AH-I001](../2026-12-22-dogfood-executor/INTENT.md) (PRs #70 and #72) covers the Mac runner, the `worker_result`, token usage and the local-model health check. This INTENT starts where it ends.
- Moving the interactive run helper into the repo (queue item A5) has no SPEC here: the runner job of AH-I001 already covers the run half, and S08 covers the judge half.

## Done when

- [ ] No failed run or verification in ten consecutive dogfood runs lacks a named cause (S01, S03, S06).
- [ ] The same seed passes twice, and two suites pass side by side (S02).
- [ ] A run survives the loss of its first provider (S05).
- [ ] Every run has one valid record (S04).
- [ ] The ratchet gives one verdict per commit (S09).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Each SPEC | its `Verifier` block and boundary check | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- No gate, threshold or hook becomes weaker.
- `goal.ex`, `workshop.goal.ex` and `agent.ex` change in one SPEC at a time: AH-I001-S01, then S03, S04, S05.

## Non-goals

- New providers or paid defaults.
- The Barulho renames.

## Assumptions

- AH-I001-S01 lands before S03; if it is dropped, S03 needs a new look at its base. S02 also lands first, so that the new tests are isolated.

## Open questions

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | When may S03 to S05 start? | (a) when AH-I001-S01 is `done`, pilot included; (b) now that PR #72 is merged | (a), as written: the pilot slice edits the same files | (a) | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, owner answer "Vamos com suas sugestõe sempre" to the question "a S03 começa depois do merge do #79 ou já?" |

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I002-S01](S01-verify-names-failing-check.spec.md) | Every failed verification names the failing check | critical | draft | — |
| [AH-I002-S02](S02-isolated-test-suites.spec.md) | Test suites run in parallel without sharing state | high | draft | — |
| [AH-I002-S03](S03-goal-loop-provider-errors.spec.md) | The goal loop reports the real provider error | high | draft | AH-I002-S02, AH-I001-S01 |
| [AH-I002-S04](S04-per-run-record.spec.md) | One record per goal run | critical | draft | AH-I002-S03 |
| [AH-I002-S05](S05-provider-health-fallback.spec.md) | Provider health check and automatic fallback | critical | draft | AH-I002-S03, AH-I002-S04 |
| [AH-I002-S06](S06-cavaco-nil-text.spec.md) | Cavaco never returns an empty answer as success | high | draft | — |
| [AH-I002-S07](S07-judge-caveats.spec.md) | Close the open caveats of the fail-closed judge | critical | draft | AH-I002-S06 |
| [AH-I002-S08](S08-judge-long-diffs.spec.md) | The cheap judge gives a verdict on long diffs | critical | draft | AH-I002-S07 |
| [AH-I002-S09](S09-merge-base-ratchet.spec.md) | The ratchet compares with the merge-base | critical | draft | AH-I002-S01 |
| [AH-I002-S10](S10-claude-real-launcher.spec.md) | `install-user` keeps the newest Claude version | high | draft | AH-I002-S02 |
