---
type: Spec
id: SPEC-H76
title: "Autonomous Intake, Decision Inbox, Plan Review and Diagram Specs"
description: "Adds the owner's autonomy model over the Workshop server and pipeline: intake from chat/Slack/GitHub issue/schedule/alert, INTENT alignment and approval, automatic pickup of approved INTENTs, async decision inbox for questions, plannotator-style plan/spec review with annotations and revision diff, and mandatory diagrams (macro INTENT, each flow, architecture, WHY) in specs."
rag_index: false
tags: [spec, workshop, autonomy, intake, inbox, plan-review, diagrams, elixir, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/workshop-revamp.md
  - docs/vision/open-items.md
  - docs/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
updated: 2026-12-21T00:00:00Z
horizon: V2
status: draft
delivery: partial
delivery_note: "server never started; no tests"
acs:
  AC-1: "Any configured trigger (agent chat, Slack, GitHub issue, schedule/cron, monitoring or feedback alert) can open an INTENT draft; the owner aligns the INTENT in conversation and approves it; approved INTENTs are persisted and the agent pulls them automatically."
  AC-2: "After INTENT approval, SPEC/TASKS needing a decision go to an async decision inbox (cursor, list, answer, wait-free) with trace IDs; no session stays blocked and the answer routes back to the waiting work; errors are logged and shown to clients."
  AC-3: "Plan/spec review surface: inline annotations, comments and marks on plans, specs and screen/mockups; approve/deny with structured feedback; revision diff shows what changed; it is a client of the server API (no core patch)."
  AC-4: "Specs carry diagrams for the macro flow (INTENT), each concrete flow, architecture and WHY/trade-offs; a validator enforces presence and Mermaid rendering, and fails closed on missing or invalid diagrams."
  AC-5: "After INTENT approval the pipeline runs automatically: low-risk work proceeds within policy, the owner is woken only on defined triggers (risk, ambiguity, failed verify, cost, promotions/overrides); failures loop within a fixed budget and regressions fail the baseline gate."
---

# SPEC-H76 — Autonomous Intake, Decision Inbox, Plan Review and Diagram Specs (planning draft)

> **Status:** draft. Planning only; implementation starts only after the owner approves.
> Tasks are sized for local qwen4 or pi + NVIDIA workers.

## 1. Context

- [INTENT-V2](../../../INTENT-V2.md) §2.2: owner entry points (INTENT alignment/approval,
  async questions, plan/spec review, promotions/overrides, defined triggers) and
  automatic execution after INTENT approval.
- [Workshop vision](../../../vision/workshop-revamp.md): autonomy, decision inbox and
  cheapest-sufficient-intelligence; [open-items](../../../vision/open-items.md) item 10.
- Existing anchors: `Workshop.Channel.Broker` and the Unix-socket host, the intent
  workflow (`Workshop.Intent.*`), `Workshop.Escalation.Queue`, `Workshop.Channel.*`
  and the server protocol/pipeline from SPEC-H74. Reuse them; do not duplicate.
- Reference: [Lauren Tan talk](../../../reports/2026-12-16-lauren-tan-reference.md) — do not
  automate a bad loop; feature map and visual evidence; keep human work for what
  cannot move upward. Review surface reference: plannotator (annotations, decision
  inbox, revision diff).

## 2. Scope

In scope: intake triggers and INTENT alignment/approval queue; automatic pickup of
approved INTENTs; async decision inbox; plan/spec review data model and client
surface; diagram contract + validator for specs; autonomous runner and owner-trigger
policy.

Non-goals: decision ladder/classifiers (SPEC-H77); the web UI stack (separate open
INTENT); implementing the pipeline stages or server protocol themselves (SPEC-H74);
auto-merge without owner policy; no push without owner approval.

## 3. Design constraints

- Vertical slices under `projects/orchestrator/lib/workshop/<slice>/`; tests mirrored
  under `test/workshop/`; files `<= 750` lines; `@spec` on public functions.
- Pure decision logic (trigger policy, diagram validation, feedback shaping) separate
  from I/O; secrets/PII redacted before any persistence; evidence in `.storage/` only.
- All state changes go through the server protocol or existing event log/queue; no
  private Agent internals; no `Code.eval_*` of model input.
- Fail closed: missing INTENT approval, missing/invalid diagram, unknown trigger or
  unanswered decision stops that path and records the reason; never blocks a session
  waiting for the owner.
- Monorepo tooling: mise pins tools; new scripts run with bun, not bash.

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | Intake triggers, INTENT alignment/approval queue and automatic pickup of approved INTENTs | AC-1 | high | H74 T02, H74 T04 |
| T02 | Async decision inbox: cursor/list/answer, wait-free routing back to work, trace IDs | AC-2 | high | T01, H74 T02 |
| T03 | Plan/spec review data model and client surface: annotations, marks, approve/deny, revision diff | AC-3 | high | H74 T02 |
| T04 | Spec diagram contract and validator: macro INTENT, each flow, architecture, WHY; Mermaid | AC-4 | medium | - |
| T05 | Autonomous pipeline runner and owner-trigger policy after INTENT approval | AC-5 | high | T01, T02, T04, H74 T04 |

## 5. Verification

Per-task `done_when` (`mise run workshop:check`); spec closes with
`mise run workshop:check`, `mise run cavaco:check`, and
`hkit verify --diff --ratchet --layer all --repo .`; JUDGE runs after implementation
on the final tree. The first real run uses this repo's own SPEC/TASKS and records
evidence under `.storage/`.
