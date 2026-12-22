---
type: Architecture
id: ARQ-H03
title: Adaptive Harness and Multi-Project Intent
description: "Intent for an adaptive, project-focused harness: a conversational setup defines profiles, guardrails and skills per project; a project evolution loop proposes improvements and files core issues; the harness, orchestrator/agents and ADLC/SDLC process are separate layers."
rag_index: false
tags: [architecture, intent, adaptive-harness, profiles, orchestrator, adlc, elixir, vertical-slices, references]
related:
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/specs/SPEC-H60-project-evolution-loop.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-external-idea-references.md
  - docs/reports/2026-12-16-harness-and-adlc-research.md
  - docs/reports/2026-12-16-conversation-decisions-and-open-questions.md
  - docs/reports/2026-12-16-open-questions-round2.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
  - docs/reports/2026-12-16-web-research-addendum.md
updated: 2026-12-16T00:00:00Z
---

# ARQ-H03 — Adaptive Harness and Multi-Project Intent

## 1. Intent

Make `hkit` fit each project instead of forcing one preset onto every project.

1. A user asks to install the harness in a chat. A setup flow asks about intent, stack,
   verification commands, risk areas, model capability and desired autonomy. It shows a
   plan, and only after confirmation writes a project-specific harness: config,
   guardrails, skills and enabled tools.
2. Each model class uses a harness **profile**: `frontier`, `middle` or `local`. The
   profile controls scaffolding, tools, context policy, guardrails and thresholds.
   Guardrails that protect the user and the repo stay on in every profile.
3. A per-project **evolution loop** reads evidence (receipts, verification, hook denials,
   review findings, cost/tokens), proposes local improvements to the project harness,
   tests them in shadow/A-B before enabling, and files a GitHub issue when the defect is
   in the core.
4. The same evidence can later train a LoRA adapter for local models, limited to narrow
   behavior and only after a stable evaluation and enough verified trajectories.
5. The repository can host separate projects for the harness, the orchestrator/agents
   and the ADLC process. The harness core stays deterministic and does not depend on the
   other layers.
6. The orchestrator is a long-running Elixir **workshop** (ADR-H08): owner-created
   intents/specs/tasks, multiple bounded agent roles, durable event-sourced state and
   memory, human escalation and PR review packets, and sandboxed **code-mode** tooling
   over a versioned capability API (SPEC-H62). Rust stays the deterministic harness
   behind CLI/JSON. All code follows vertical slices (ADR-H09); deviations from best
   practices need a written performance reason.
7. **Intent comes first, design follows, JUDGE gates tasks (ADR-H12).** The workshop
   clarifies intent until it is fully understood, then a design agent produces design,
   functional/non-functional requirements, stack, milestones, draft tasks and AC recipes,
   answers every open question and passes the JUDGE gate before implementation tasks are
   materialized or dispatched.
8. **Observability and metrics are part of the contract (ADR-H10/SPEC-H63).** One linked
   event/trace model, metadata-only spans with redacted content references, explicit
   signals first, versioned metrics per tool, and milestone targets (MVP dogfood-ready,
   V1 complete vision, V2/Vn learned improvements) with fail-closed promotion.
9. **CI/CD and review are risk-tiered (ADR-H11/SPEC-H64/65/66).** PRs land through
   required `mise`/`bun`/`hkit` checks and a merge queue; deterministic risk floor plus
   JEV first-pass/System-2 escalation selects verification/review/autonomy; low-risk
   auto-merge is earned after measured evidence; post-merge failures become regression
   tests and learnings; specialized Elixir agents and a docs role (separate Tucupi
   engine) complete the ADLC.
10. **The harness is artisanal per repo; `hkit` is the shared substrate (SPEC-H59).**
    Installing `hkit` must not impose one frozen preset. Each repo composes its own
    harness from hkit primitives: conventions/rules, project skills, hooks/guardrails,
    verify commands/path rules, profiles, custom packs/verifiers and host shims. The
    owner/agent can add, remove and tune this per repo as the project learns; safety
    invariants (Bronze read-only, secret/PII redaction, fail-closed verification,
    receipts, no bypass) remain the hard floor and cannot be weakened by generated hooks
    or rules. The core stays deterministic and small; adaptivity lives in project
    config, skills and thin hooks.

## 2. Layers

| Layer | Owns | Does not own |
|---|---|---|
| Harness (`hkit`) | Tool registry, context assembly, deterministic guards, verification commands, receipts/state, named feature flags | Model choice, gate order between agents, autonomy policy, process decisions |
| Orchestrator / agents (Elixir workshop) | Which agent runs, which model and profile, task order, sandbox/worker lifecycle, retries and limits, durable state/memory, escalation packets, code-mode capability API | Deterministic checks, evidence format, core guards |
| ADLC / SDLC | Intent and specs, acceptance criteria, evidence rules, review policy, decision traces, autonomy level, learnings | Direct execution, core implementation, silent edits to the harness |

Dependency rule: ADLC/SDLC -> orchestrator/agents -> harness. Nothing flows back.

## 3. Profiles and metrics

- Tier is the model capability class (`frontier`, `middle`, `local`); a profile is the
  named harness configuration chosen for that tier and task risk.
- Unknown model falls back to the more conservative profile.
- Metrics are recorded per model x profile x task type: success rate, tokens per solved
  task, cost, cache hit, turns, verify PASS rate, hook-denial precision, retries,
  bypass/escape and post-merge regressions.
- A profile becomes default for a model only after measured A/B evidence; otherwise it
  stays experimental.

## 4. Evidence and references

These are the sources behind the intent. They are surveys, not proof of adoption.

External repositories:
- [AIGNE DocSmith](https://github.com/AIGNE-io/aigne-doc-smith): confirm intent and
  document structure before generating docs.
- [Strands Agents](https://github.com/strands-agents): model-agnostic harness/SDK with
  lifecycle controls, hooks, sandbox (`box`) and stateful workspace (`stash`).
- [Microsoft FreeHand](https://github.com/microsoft/FreeHand): minimal harness for
  frontier models; weaker models still do better with a fuller harness.
- [VectifyAI PageIndex](https://github.com/vectifyai/pageindex): vectorless tree index
  and reasoning-based retrieval.
- [Microsoft AI Agents for Beginners](https://github.com/microsoft/ai-agents-for-beginners):
  18-lesson conceptual reference.
- [Trail Code](https://github.com/trailhq/Trail-Code): tree-sitter code map plus
  learnings recorded from conversations and checked before PR.

AI Engineer talks (full list and reading notes in
[2026-12-16-external-idea-references.md](../reports/2026-12-16-external-idea-references.md)):
- [I deleted 90% of my harness](https://ai.engineer/talks/AnUH-wLTizU-i-deleted-90-my-harness-it-got.md):
  minimal harness cost half with similar scores; benefit depends on model capability.
- [What if the harness mattered more than the model?](https://ai.engineer/talks/2e9ANoOEn28-what-if-harness-mattered-more-than-model.md):
  weaker models are more sensitive to harness choice.
- [Your Agent Didn't Fail. Your Harness Did.](https://ai.engineer/talks/BInpv7lGp1o-your-agent-didnt-fail-your-harness-did.md):
  own state, order mutation, prove action with receipts.
- [Harnesses in AI: A Deep Dive](https://ai.engineer/talks/C_GG5g38vLU-ai-agent-harnesses.md):
  harness vs agent loop; tool registry, context, guardrails, verification.
- [Harness Engineering](https://ai.engineer/talks/am_oeAoUhew-harness-engineering.md) and
  [Building AI Systems that Ship](https://ai.engineer/talks/vy7o1g2iHY8-pruning-agent-skills.md):
  durable guardrails, gates in code, evidence hashes, failures as harness bugs.
- [Anthropic's Applied AI team on the Evolution of Agentic Surfaces](https://ai.engineer/talks/K0X9QDRkIdg-anthropics-applied-ai-team-on-evolution-agentic.md):
  harness primitives encode model assumptions and must evolve.
- [Codex, Behind the Harness](https://ai.engineer/talks/shRR1e2HXMk-codex-behind-harness.md):
  app-server and inference protocol split; context size, flexibility, cacheability.
- [From Chaos to Choreography](https://ai.engineer/talks/2czYyrTzILg-from-chaos-choreography-multi-agent-orchestration.md):
  orchestration vs choreography, immutable state, data contracts, circuit breakers, Saga.
- [Earning Autonomy](https://ai.engineer/talks/PEkRWqhBbl4-earning-autonomy-from-missions-workstreams.md):
  autonomy levels L1–L4 and the regret-free merge rate.
- [Why Software Factories Fail](https://ai.engineer/talks/Ib5GBkD555M-why-software-factories-fail.md):
  tests do not reward maintainability; design before implementation.
- [The New Code](https://ai.engineer/talks/8rABwKRsec4-specifications-are-the-new-code.md):
  the spec is the durable source; code is a lossy projection.
- [All Code Is Slop (Except Mine)](https://ai.engineer/talks/O_zcc6Xl12g-all-code-is-slop-except-mine.md)
  (Lauren Tan): inverse trust pyramid (codebase -> static analysis -> verification ->
  prose -> human review); code is memory; turn each correction into a check or API
  change; do not automate a bad loop. Notes in
  [2026-12-16-lauren-tan-reference.md](../reports/2026-12-16-lauren-tan-reference.md).
- [Stop Using RAG as Memory](https://ai.engineer/talks/T5IMo5ntyhA-stop-using-rag-as-memory.md),
  [Why your agents need decision traces](https://ai.engineer/talks/B9h9ovW5H9U-why-your-agents-need-decision-traces-not.md)
  and [Turning Agent Memory Into Skills That Work](https://ai.engineer/talks/XPj3mIKEtI4-turning-agent-memory-into-skills-that-work.md):
  typed domain memory, decision traces and skill distillation with provenance.
- PR/review and workshop references: [Stop Prompting, Start Delegating](https://ai.engineer/talks/OU0iA4Xo3Xw-stop-prompting-start-delegating.md)
  (shared plans, isolated machines, recurring checks, manageable review queue),
  [Agentic SDLC at Uber](https://ai.engineer/talks/17-YSUHo6Lk-agentic-sdlc-at-uber-building-blocks-ubers.md),
  [AI-powered entomology](https://ai.engineer/talks/TswQeKftnaw-ai-powered-entomology-lessons-from-millions-ai.md)
  (avoid pedantic AI review noise),
  [Agents Don't Do Standups](https://ai.engineer/talks/VMemhtlsoNk-agents-dont-do-standups-building-post-engineer.md)
  and [Build the Workshop Before the Software Factory](https://ai.engineer/talks/JNexz3Tbiu8-build-workshop-before-software-factory.md).
- Elixir evidence and limits: [2026-12-16-elixir-and-llm-coding.md](../reports/2026-12-16-elixir-and-llm-coding.md)
  (AutoCodeBench critique, Elixir 1.20 types, ElixirLS/Tidewave tooling, Gauntlet).
- Consolidated decisions and open questions:
  [2026-12-16-conversation-decisions-and-open-questions.md](../reports/2026-12-16-conversation-decisions-and-open-questions.md).

## 5. Specs

- [SPEC-H59](../apps/hkit/specs/SPEC-H59-adaptive-project-harness.md): setup flow, profiles and
  metrics.
- [SPEC-H60](../apps/hkit/specs/SPEC-H60-project-evolution-loop.md): per-project evolution loop,
  shadow/A-B proposals and core issue drafts.
- [SPEC-H61](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md): orchestrator/ADLC boundary, trust
  verification loop and open questions.
- [SPEC-H62](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md): workshop runtime,
  roles, durable state/memory, escalation, PR review contract and code-mode tooling.
- [SPEC-H63](../apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md): observability,
  traces, evaluations, metric dictionary and milestone success targets.
- [SPEC-H64](../apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md): CI/CD with mise/bun,
  risk-tiered checks, auto-merge policy, post-merge learning and `workshop.setup`.
- [SPEC-H65](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md): JEV
  risk/review cascade, specialized Elixir agents by stage, docs role vs Tucupi.
- [SPEC-H66](../apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md):
  testable AC contract, verification recipes, UX screenshots/video/traces, Definition of
  Done and fast loop vs hot reload.
- [ADR-H07](../adr/ADR-H07-multi-project-and-adaptive-harness.md): repository layout
  boundary (accepted; existing paths unchanged, physical creation of `projects/` waits
  for validation of the design set).
- [ADR-H08](../adr/ADR-H08-elixir-workshop-runtime.md): Elixir workshop runtime,
  durable state, code mode and Rust boundary (accepted).
- [ADR-H09](../adr/ADR-H09-vertical-slice-architecture.md): vertical slices for all code
  and performance-only exceptions (accepted).
- [ADR-H10](../adr/ADR-H10-observability-traces-and-metrics.md): observability, traces
  and metrics (proposed).
- [ADR-H11](../adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md): CI/CD, auto-merge,
  risk-tiered review and post-merge learning (proposed).
- [ADR-H12](../adr/ADR-H12-intent-first-design-gate-and-judge.md): intent-first design
  gate and JUDGE before implementation tasks (proposed).

## 6. Non-goals (for the first slice)

- Automatic change of core code or PRs/issues from dream/evolution without approval; PRs for JUDGE-approved tasks are allowed, and gated low-risk auto-merge follows ADR-H11 once evidence allows.
- Auto-opening GitHub issues without consent, dedupe or secret redaction.
- Merging Tucupi's documentation engine into the workshop (docs role consumes it via a
  contract when available).
- A new daemon or always-on service for the dream/self-improvement loop (the Elixir
  workshop OTP service in ADR-H08 is the explicit exception; the dream role stays
  `--once`).
- LoRA training before a verified dataset and held-out evaluation exist.
- Physically moving files in this change.
