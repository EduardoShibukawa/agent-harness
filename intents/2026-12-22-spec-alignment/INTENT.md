---
kind: intent
id: AH-I006
title: "Spec alignment: every SPEC is questioned and judged before the owner approves it"
state: active
priority: 1
requested_at: 2026-12-22
source: "owner request of 2026-12-22, relayed by the Orca coordinator and drafted by Claude for the owner to confirm"
milestones:
  - id: L1
    title: "Formal alignment step"
    specs: [AH-I006-S01]
updated: 2026-12-22
---

# AH-I006 — Spec alignment: every SPEC is questioned and judged before approval

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, `pause`, secrets rule) and
> [`intents/README.md`](../README.md). **AH-I006-S01 is approved by the owner (2026-12-22); only the owner approves a SPEC.**

## Goal

A SPEC reaches the owner's approval only after every open question has an owner answer written
into the text, and a judge of a different model family has reviewed that exact text.

## For whom

The owner, who approves SPECs and should not have to find their holes; and the executor, which
reads only the SPEC file.

## Context

- Today a SPEC goes from `draft` to `aligned` when the author says it is ready. No check and no
  second reader stands between them ([README](../README.md), section "Estados").
- `docs/intent.md` describes the flow INTENT → SPEC → TASKS → JUDGE → VERIFIER. The judge exists
  for code, not for SPECs.
- PR #76 adds 38 draft SPECs. Several carry blocking questions, so the gap is now a real queue.
- **Why a new INTENT and not [AH-I001](../2026-12-22-dogfood-executor/INTENT.md):** AH-I001 is
  about running an approved slice with a local model on the Mac. This is about what happens
  before approval. Its done criteria, risks and touch files are different, and AH-I001 is
  already `active` with an approved SPEC. AH-I002 to AH-I005 are taken by PR #76.

## Done when

- [ ] No SPEC becomes `aligned` without a non-blocking verdict on its current text (S01).
- [ ] No approval counts when its `spec_hash` differs from the judged `spec_hash` (S01).
- [ ] Every owner answer is in the SPEC file with evidence that can be checked again (S01).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| AH-I006-S01 | its `Verifier` block and boundary checks | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- Approval stays human. The judge informs it and can block it, never give it.
- The judge is codex, a different family from the Claude author. The owner accepted the judge
  and its cost.
- Public repo: no secrets, addresses, machine names, ports or home paths in any file or log.

## Non-goals

- Judging code or PRs; Parts A and B of the rubric already cover that.
- Changing merge rules, risk classes or the approval rule itself.

## Assumptions

- The model the owner picks is available where the judge runs. The first boundary check proves it.

## Open questions

The questions are in [AH-I006-S01](S01-alignment-step.spec.md#questions-for-the-owner), because
the executor reads only the SPEC.

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I006-S01](S01-alignment-step.spec.md) | Formal alignment step before approval | critical | approved | — |
