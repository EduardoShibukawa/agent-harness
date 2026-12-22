---
kind: intent
id: AH-I004
title: "V2: a real agent, a real pipeline and owner entry points"
state: aligning
priority: 3
requested_at: 2026-12-22
source: "owner goal and queue of 2026-12-22 (GOAL2 handoff), drafted by Claude for the owner to confirm"
milestones:
  - id: C1
    title: "Cavaco does real work (H73)"
    specs: [AH-I004-S01, AH-I004-S02, AH-I004-S03]
  - id: C2
    title: "Workshop on Cavaco: server and pipeline (H74)"
    specs: [AH-I004-S04, AH-I004-S05, AH-I004-S06]
  - id: C3
    title: "Observability, evals, first slice (H74)"
    specs: [AH-I004-S07, AH-I004-S08]
  - id: C4
    title: "Owner entry points (H76)"
    specs: [AH-I004-S09, AH-I004-S10, AH-I004-S11]
  - id: C5
    title: "Decision ladder (H77)"
    specs: [AH-I004-S12, AH-I004-S13]
  - id: C6
    title: "Memory (H78)"
    specs: [AH-I004-S14, AH-I004-S15]
updated: 2026-12-22
---

# AH-I004 — V2: a real agent, a real pipeline and owner entry points

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, `pause`, secrets rule) and
> [`intents/README.md`](../README.md). **All SPECs here are drafts; the owner approves them one by one.**

## Goal

Make V2 work end to end: Cavaco uses tools, Workshop runs the pipeline on top of it, the owner approves an intent once and answers questions, and the result comes with evidence.

## For whom

The owner, who aligns, approves and answers; the agents that do the work.

## Context

- [`docs/INTENT-V2.md`](../../docs/INTENT-V2.md) and SPEC-H73, H74, H76, H77, H78. SPEC-H75 (hkit any-repo dogfood) is not in this queue.
- Many V2 modules exist as stubs that return success. Each SPEC lists the ones it replaces, read from the code on 2026-12-22.
- Two security gaps matter most: approval can be forged by a client, and an intent is stored unredacted when redaction fails (S09). The server is not started today, so neither is exposed.
- [`docs/intent.md`](../../docs/intent.md) puts vertical refactoring before V2 in its priorities.

## Done when

- [ ] Cavaco completes a task with real tool calls over its socket (S01 to S03).
- [ ] One repo SPEC runs through all stages, and a planted regression fails (S04 to S08).
- [ ] An approved intent runs to evidence with no human step except its questions (S09 to S11).
- [ ] Every decision has a layer, reason and cost (S12, S13).
- [ ] Memory survives sessions, stays bounded and has provenance (S14, S15).

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Each SPEC | its `Verifier` block and boundary check | see SPEC | every command exits 0 |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |

## Constraints

- One GPU job at a time, under the runner lock; no second LLM server.
- No push or merge by the Workshop pipeline.
- Files stay at most 750 lines; `server.ex` methods move to one module per area.

## Non-goals

- A web UI, HTTP transport, a Rust NIF, LoRA training, the Barulho renames.

## Assumptions

- The local model can use tools; S01 measures this first.

## Open questions

| # | Question | Options | Recommendation | Answer | Evidence |
|---|---|---|---|---|---|
| Q1 | Which local model is the V2 default? | (a) the one AH-I001 uses (qwen4 through llm-homelab); (b) another one you name | (a): one model on the GPU, and the pilot gives its first numbers | | |
| Q2 | Is SPEC-H75 part of this milestone? | (a) yes, in a later INTENT; (b) no | (a): it is in the V2 row of the vision but not in the queue | | |

## SPECs

| SPEC | Title | Risk | State | Depends on |
|---|---|---|---|---|
| [AH-I004-S01](S01-cavaco-tools-loop.spec.md) | Cavaco can call tools (H73 T03) | high | draft | AH-I002-S06 |
| [AH-I004-S02](S02-cavaco-server-runs-loop.spec.md) | The Cavaco server runs the real loop (H73 T04, T05, T08) | high | draft | AH-I004-S01 |
| [AH-I004-S03](S03-cavaco-parity-extensions.spec.md) | Skills, packages, MCP, memory file and checkpoints work (H73 T06, T07) | high | draft | AH-I004-S02 |
| [AH-I004-S04](S04-workshop-over-cavaco.spec.md) | Workshop runs on Cavaco, with an optional hkit bridge (H73 T09, H74 T01, T03) | high | draft | AH-I004-S02, AH-I002-S05 |
| [AH-I004-S05](S05-workshop-server.spec.md) | The Workshop server is supervised and authenticated (H74 T02) | high | draft | AH-I004-S04 |
| [AH-I004-S06](S06-pipeline-stages.spec.md) | Real pipeline stages with a baseline (H74 T04) | high | draft | AH-I004-S05, AH-I002-S08 |
| [AH-I004-S07](S07-workshop-observability.spec.md) | Every stage leaves an event and a metric (H74 T05) | high | draft | AH-I004-S06, AH-I003-S04 |
| [AH-I004-S08](S08-evals-and-dogfood-slice.spec.md) | Evals and the first V2 dogfood slice (H74 T06, T07) | high | draft | AH-I004-S07, AH-I003-S05 |
| [AH-I004-S09](S09-intake-and-inbox.spec.md) | Intake and decision inbox are safe and durable (H76 T01, T02) | high | draft | AH-I004-S05 |
| [AH-I004-S10](S10-plan-review-and-diagrams.spec.md) | Plan review with annotations and a diagram gate (H76 T03, T04) | high | draft | AH-I004-S09 |
| [AH-I004-S11](S11-autonomous-runner.spec.md) | Approved intents run by themselves and wake the owner when needed (H76 T05) | high | draft | AH-I004-S08, AH-I004-S09, AH-I004-S10 |
| [AH-I004-S12](S12-decision-ladder.spec.md) | Decision ladder: rules, judge, then LLM (H77 T01, T03, T04) | high | draft | AH-I004-S07 |
| [AH-I004-S13](S13-classifier-and-promotion.spec.md) | Local classifier, promoted only on evidence (H77 T02, T05) | high | draft | AH-I004-S12, AH-I004-S08 |
| [AH-I004-S14](S14-memory-core.spec.md) | Memory works across sessions and scopes (H78 T01, T02, T03) | high | draft | AH-I004-S02 |
| [AH-I004-S15](S15-memory-learning.spec.md) | Useful memory is promoted, the rest expires (H78 T04, T05) | high | draft | AH-I004-S14, AH-I004-S08 |
