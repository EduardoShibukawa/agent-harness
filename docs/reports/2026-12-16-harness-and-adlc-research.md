---
type: Report
title: Harness (first) and Orchestrator / ADLC — Ordered Research Notes
date: 2026-12-16
status: reference
related:
  - docs/INDEX.md
  - docs/reports/2026-12-16-external-idea-references.md
---

# Harness (first) and Orchestrator / ADLC

Research notes in the requested order. Sources are AI Engineer talks read as Markdown
(append `.md` to a talk URL; index at <https://ai.engineer/data.md>) plus the earlier
repository survey in `2026-12-16-external-idea-references.md`. Nothing is decided here.

## Part A — Harness (priority)

### A1. What a harness is

- A harness is everything around the model that grounds behavior in a controlled
  environment, not just the agent loop. Components named: tool registry, model, context
  management, guardrails, agent loop, verification
  ([Harnesses in AI: A Deep Dive, Tejas Kumar](https://ai.engineer/talks/C_GG5g38vLU-ai-agent-harnesses.md)).
- Guardrails live in application code: max iterations stop the loop, max messages trigger
  context trimming, and the trace records context size and whether trimming happened.
- Verification checks external evidence (lint, tests, final state), not the model's claim.
  An outer harness loop can retry a inner attempt a bounded number of times.
- Predictable, sensitive steps (authentication) belong to the harness, not the model.

### A2. Failures are harness failures

[Your Agent Didn't Fail. Your Harness Did.](https://ai.engineer/talks/BInpv7lGp1o-your-agent-didnt-fail-your-harness-did.md)
(Vinoth Govindarajan) names three boundaries and five failure shapes:

- Boundaries: **own the state**, **order the mutation**, **prove the action**.
- Shapes: state hole (delivery succeeded, durable state missing), overlapping writers
  (stale snapshot erases a write), dangling tool call (missing result blocks the loop),
  approval drift (capability is not execution), missing edge proof (internal success,
  user sees nothing).
- Rules: one ordered commit path; bound every wait (deadline, timeout, max attempts,
  terminal state); receipt proves what was allowed, attempted, executed and confirmed.

### A3. Minimal vs heavy harness

- [I deleted 90% of my harness](https://ai.engineer/talks/AnUH-wLTizU-i-deleted-90-my-harness-it-got.md)
  (Philipp Schmid): four harnesses over ~350 tasks scored 69.4–74.9%, but Bash-only cost
  about half per task. Stronger models combined many commands in one script; a weaker
  model followed the same steps with or without extra tools and saved little.
- [What if the harness mattered more than the model?](https://ai.engineer/talks/2e9ANoOEn28-what-if-harness-mattered-more-than-model.md)
  (Aditya Bhargava): HarnessBench (six harnesses, 106 tasks) scored 52.4% to 76.2%, and
  weaker models were **more sensitive** to harness choice. Harness components listed:
  tools, safety (interrupts/handlers/scoped tools), autonomy, reasoning, subagents for
  context separation, prompt optimization.
- Reconciliation: harness **investment** (good tools, scoped safety, feedback loops)
  helps weak models more; harness **scaffolding** (long prompts, many preset tools,
  workflow rules) costs strong models tokens and can be removed. FreeHand found minimal
  lost to first-party harnesses on weaker models. Guardrails stay in both cases.

### A4. Harness engineering and gates

- [Harness Engineering](https://ai.engineer/talks/am_oeAoUhew-harness-engineering.md)
  (Ryan Lopopolo): turn recurring human feedback into durable guardrails (docs, ADRs,
  lint, structural tests, reviewer agents); deliver context just in time, not all in the
  first prompt; treat the LLM as a fuzzy compiler whose acceptable output is defined by
  specs and constraints.
- [Building AI Systems that Ship](https://ai.engineer/talks/vy7o1g2iHY8-pruning-agent-skills.md)
  (Nick Nisi): rebuild the workflow as a state machine with explicit gates between
  implementer, verifier, reviewer, closer and retro. Evidence must be hard to fake: a
  marker file was replaced by a SHA-256 hash of real test output. "Enforce, don't
  instruct; guide, don't prescribe; measure, don't assume." Each recurring failure is a
  bug in the harness; the retro turns it into a guardrail or scoped memory.
- [How to Build Quality Gates into Agentic Coding Workflows](https://ai.engineer/talks/-AKPRSYccJc-build-quality-gates-into-agentic-coding-workflows.md)
  (Nnenna Ndukwe): separate the behavior plan from the build session plan; share the
  same rules and skills across planning, implementation and review; run deterministic
  gates and TDD before the PR. A prose rule is not a deterministic CI gate unless a
  check enforces it.

### A5. Reference architecture: Codex

- [Codex, Behind the Harness](https://ai.engineer/talks/shRR1e2HXMk-codex-behind-harness.md)
  (Dominik Kundel): two protocols divide the path: **app-server** (UI to harness,
  JSON-RPC) and **Responses API** (harness to model inference).
- Context construction optimizes three properties: size, flexibility (skills/plugins/MCP
  must not bloat), cacheability. A demo first request was 72% model instructions, 15%
  skills, 8% tool registry, 4% permissions, <1% task — instructions dominate the fixed
  cost.
- Compaction replaces history with a compact item; it is a context handoff, not a
  guarantee that every detail survives.

### A6. Harness must evolve with the model

- [Anthropic's Applied AI team on the Evolution of Agentic Surfaces](https://ai.engineer/talks/K0X9QDRkIdg-anthropics-applied-ai-team-on-evolution-agentic.md):
  harness primitives encode assumptions about model limits. Context resets helped
  Sonnet 4.5 ("context anxiety") but became pure overhead with Opus 4.5, adding latency
  and discarding cache. "When the model moves and the harness doesn't, it degrades the
  agent."
- Mitigations: small independent replaceable components; durable session log separate
  from the context window (window is a view of history); decouple reasoning (brain) from
  execution (hands/sandbox); session state machine with state in the log, not a process.

### A7. Harness implications for our split

- Harness owns: tool registry, sandboxed execution, context assembly/compaction,
  deterministic guards, verification commands, receipts/state, config flags.
- Orchestrator/ADLC owns: model choice, harness profile (guided / standard / minimal),
  gate order between agents, judge/review policy, autonomy level, evidence decisions.
- Always keep guardrails (sandbox, verify, receipts); vary presets by model capability.
- Metrics to track per run: success rate, tokens per solved task, cost, cache hit,
  turns, reverts and follow-up fixes.

## Part B — Orchestrator and Agent Development Lifecycle (ADLC)

### B1. Orchestration boundaries

- [From Chaos to Choreography](https://ai.engineer/talks/2czYyrTzILg-from-chaos-choreography-multi-agent-orchestration.md)
  (Sandipan Bhaumik): adding agents adds a distributed system. Choreography is
  event-driven and autonomous; orchestration has a coordinator that owns the execution
  graph, state, retries and logs. Simple + high autonomy -> choreography; complex + low
  autonomy -> orchestration; complex + high autonomy -> choreography with Saga
  compensation.
- Patterns: immutable versioned state snapshots (append-only for audit/replay), data
  contracts at handoffs (schema + confidence + sources), circuit breakers (closed/open/
  half-open), Saga compensation (each step has execute and compensate; reverse order on
  failure). Ownership boundary: agents do work; the orchestrator decides when they run,
  what state they receive and what happens on failure.
- Orchestration is a narrower concern than the harness: the harness includes
  orchestration plus permissions, context, state and evidence.

### B2. ADLC and intent-to-deploy

The term has two meanings: *agent development lifecycle* (build/test/deploy/monitor an
agent) and *agentic development lifecycle* (agents execute the SDLC while humans set
intent, boundaries and review). For this repo the second is the closer fit, with the
first applying to the agents themselves.

From intent to deploy with trust:

- [The SDLC You Build Yourself](https://ai.engineer/talks/ojJXgXLUQFc-sdlc-you-build-yourself.md)
  (Atlassian): work item (ticket), context engine, agent assignment and trigger are
  separate choices; review agent enforces standards. Prose standards are not
  deterministic CI. Autonomous work needs separate controls for spend and human review
  capacity, and explicit pauses for missing requirements and completed changes awaiting
  judgment.
- [Earning Autonomy](https://ai.engineer/talks/PEkRWqhBbl4-earning-autonomy-from-missions-workstreams.md)
  (Luke Alvoeiro, Factory): a workstream is a standing goal with an orchestrator,
  identity, environment and memory. Autonomy levels: L1 pauses for human review at spec,
  PR and merge; L4 auto-merges. Confidence comes from measured outcomes, e.g. the
  **regret-free merge rate** (merged changes that never need revert or follow-up fix),
  compared between agent-written and human-written PRs. Code authorship, automatic
  intake and merge permission are separate kinds of autonomy.
- [Why Software Factories Fail](https://ai.engineer/talks/Ib5GBkD555M-why-software-factories-fail.md)
  (Dex Horthy): a harness cannot fix a missing training objective. Tests reward passing
  behavior, not maintainability. Agree design (types, signatures, call graph) before
  implementation so review checks agreed decisions instead of renegotiating them.
- [The New Code](https://ai.engineer/talks/8rABwKRsec4-specifications-are-the-new-code.md)
  (Sean Grove): the spec is the durable source of intent; code is a lossy projection.
  Specs can have interfaces, consistency checks and clause-linked examples that act as
  tests.
- [Stop Telling Agents How](https://ai.engineer/talks/7T-gldvgfpo-stop-telling-agents.md)
  (OpenProse): a contract states the outcome and requirements; a job is a contract plus
  a trigger. Fresh review sessions counter self-review. Weakness: the agent can still
  declare itself done; the verifier was proposed, not demonstrated.
- Memory and learning: domain-typed memory (Zep), decision traces as precedents (Neo4j),
  and memory-to-skill distillation with grounding, coverage, coherence, versioning and
  drift checks (Neo4j). Details in `2026-12-16-external-idea-references.md` §9.

### B3. Draft ADLC loop (proposal for discussion)

1. **Intent/spec:** problem, scope, acceptance criteria, verification commands, non-goals.
2. **Design:** types, signatures, call graph and test points when the change is not
   trivial; choose the autonomy level for this workstream.
3. **Dispatch:** orchestrator picks worker model, harness profile, context package,
   sandbox and budget; writes an immutable task record.
4. **Implement:** worker runs inside harness guardrails.
5. **Verify:** deterministic gates (build, tests, lint, ratchet, structural checks) with
   receipts and hashed output; no marker files.
6. **Review:** independent session/agent (ideally another model family) checks the spec,
   rules and design; findings return to implementation with a capped loop.
7. **Decide/merge:** merge only at the allowed autonomy level; human gate until the
   measured regret-free merge rate supports raising it.
8. **Observe:** production/usage outcomes, reverts, follow-up fixes, cost and tokens per
   solved task.
9. **Learn:** retro turns recurring failures into a harness guardrail or a scoped
   memory/skill, with provenance and review before publish.

### B4. Trust verification rules (candidates)

- Evidence is produced by deterministic commands and bound to the artifact (hash of
  output, not a claim).
- Verifier and reviewer must be separate from the implementer (fresh context, different
  family when practical).
- State transitions and approvals are recorded in append-only form; one ordered commit
  path; every wait is bounded; every action has a receipt.
- Autonomy increases only from measured outcomes, never from a single successful demo.
- A recurring agent failure is a harness/ADLC bug: fix the gate or the context, not the
  output.

### Open questions

- Which ADLC meaning do we adopt as the project name: agent development lifecycle or
  agentic development lifecycle?
- Is the orchestrator one service or a set of scripts plus an Orca bot?
- Which slice is first after research: harness profiles + receipts, or the ADLC record
  model (spec, evidence, decision traces)?
- Language for the orchestrator and ADLC projects stays open until these boundaries are
  fixed.
