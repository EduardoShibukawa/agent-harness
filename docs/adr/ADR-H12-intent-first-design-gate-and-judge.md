---
type: ADR
id: ADR-H12
title: "Intent-First Design Gate and Judge Before Implementation Tasks"
description: "Requires a design agent to fully understand intent, then produce design, functional/non-functional requirements, stack, milestones and task breakdown, answer all open questions and pass the JUDGE gate before implementation tasks are created or dispatched."
rag_index: false
tags: [adr, intent, design, requirements, judge, jev, workflow, adlc, gate]
related:
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/reports/2026-12-16-harness-and-adlc-research.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
status: Accepted
deciders: [owner]
---

# ADR-H12 — Intent-First Design Gate and Judge Before Implementation Tasks

> **Status:** Accepted (2026-12-16, round 4). No implementation yet; workflow details are
> in [SPEC-H61](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md),
> [SPEC-H62](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md) and
> [SPEC-H65](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md).

## Context

1. The owner observed that the most important step is understanding the initial user
   **intent**. The user may provide more or less context; design must not start until the
   intent is fully understood.
2. Only after intent is understood should the system produce design, functional and
   non-functional requirements, stack choices, milestones and tasks, answer all open
   questions, and pass the JUDGE before creating implementation tasks.
3. Existing specs already have a planner/spec critic, design gate and `hkit-judge`
   cascade (`SPEC-H01`), but the workflow does not make intent completeness and a
   judge-passed design packet a hard precondition for task creation. Without that gate,
   agents can jump from a vague request to code and discover missing requirements during
   implementation or review.
4. Evidence: "Why Software Factories Fail" says agree design (types, signatures, call
   graph) before implementation; "The New Code" says the spec is the durable source of
   intent; "Stop Telling Agents How" separates contract from trigger; `SPEC-H01` already
   provides deterministic scorecard + JEV System-1 -> System-2 `G0/G1/G2` validation.

## Decision

1. **Intent understanding is a hard first phase.** The intent clarifier (planner/spec
   critic role) produces an `intent_contract`: goal, users/stakeholders, context,
   constraints, success criteria, non-goals, assumptions and open questions. Blocking
   questions are answered by the owner or explicitly deferred with owner and deadline.
   Design does not start while a blocking intent question is open.
2. **A dedicated design agent owns the design packet.** After intent is understood, the
   design agent produces: design (architecture, contracts, state/data, failure modes,
   security, observability, VSA slices), functional requirements (FR), non-functional
   requirements (NFR), stack/tooling choices (including `mise`/`bun`/Elixir where
   relevant), milestones, task breakdown with acceptance criteria/dependencies/risk
   class, and answers to every open question. It asks the human instead of guessing.
3. **JUDGE is a mandatory gate before task creation.** The design packet is reviewed by
   the JUDGE cascade: deterministic checks first, JEV System-1 as cheap calibrated
   triage, System-2 `G0/G1/G2` on low confidence/risk paths/class disagreement, and
   human approval for critical/high or unresolved conflicts. Only a `PASS` verdict
   allows tasks to be materialized (`tasks_defined`) and dispatched. `FAIL` or
   `NEEDS_CHANGES` returns to design/intent with a bounded loop; repeated failure
   escalates to the owner.
4. **Tasks are drafts until the gate passes.** The design packet may include a proposed
   task breakdown, but the task store/queue does not create dispatchable tasks or assign
   workers before JUDGE PASS. Each materialized task links to intent, design, FR/NFR,
   milestone, AC, risk class and verification commands.
5. **JEV as a reviewer is a first pass, not the only judge.** JEV can cheaply screen
   scope fit, intent/claim groundedness, anti-slop risk, review depth and risk class;
   System-2 and deterministic checks remain authoritative for correctness and safety.
   JEV must be calibrated against labeled outcomes before any blocking use; offline or
   low confidence escalates fail-closed.
6. **The gate is recorded.** Intent contract, design packet, judge verdict, open
   questions/answers, owner decisions and task materialization are append-only events
   with trace IDs and hashes; the next session can reconstruct why tasks exist.

## Consequences

- Positive: fewer wrong-direction implementations; requirements/stack/milestones are
  explicit before code; tasks are traceable to intent and AC; judge findings are cheaper
  to fix at design time; owner answers become durable context.
- Negative/risks: more upfront latency and owner questions; over-design or analysis
  paralysis; JEV/System-2 may reject good designs or be gamed; design packet can become
  long prose. Mitigations: bounded clarification rounds, explicit "smallest design"
  rule, deterministic checks first, JEV only as triage, System-2 rubric, human
  escalation, and a small design packet template.
- Existing SPEC-H62 states/roles are amended: add intent-understood and design/judge
  states; add the design agent role; task creation moves after JUDGE PASS.

## Alternatives rejected

- **Jump from intent to implementation tasks:** current failure mode; rejected.
- **Let the implementer design while coding:** hides missing requirements and makes
  review renegotiate design; rejected for non-trivial work.
- **JEV alone approves the design:** non-deterministic and uncalibrated; rejected in
  favor of deterministic checks + JEV triage + System-2 + human for high risk.
- **Create tasks first and let JUDGE filter them:** wastes task/queue state and invites
  premature dispatch; rejected in favor of draft breakdown + materialize after PASS.

## References

- [Why Software Factories Fail](https://ai.engineer/talks/Ib5GBkD555M-why-software-factories-fail)
- [The New Code](https://ai.engineer/talks/8rABwKRsec4-specifications-are-the-new-code)
- [Stop Telling Agents How](https://ai.engineer/talks/7T-gldvgfpo-stop-telling-agents)
- [SPEC-H01 — PR Scorecard & Judge Cascade](../apps/data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md)
- [2026-12-16-harness-and-adlc-research.md](../reports/2026-12-16-harness-and-adlc-research.md)
