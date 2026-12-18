---
type: Report
title: "Elixir Agent Stages, JEV Review and Documentation Boundary (Tucupi)"
date: 2026-12-16
status: reference
rag_index: false
tags: [elixir, agents, otp, jev, review, documentation, tucupi, okf, adlc]
related:
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/best-practices/elixir.md
---

# Elixir Agent Stages, JEV Review and Documentation Boundary

Research notes behind SPEC-H64/H65 and ADR-H11/H12. This is a survey, not a claim that
every stage needs a separate agent.

## 1. Elixir lifecycle stages and checks

| Stage | Main artifacts | Deterministic feedback | Agent specialization candidate |
|---|---|---|---|
| Setup/scaffold | Mix app, deps, config, supervision tree, `mise` tasks | `mix format --check-formatted`, `mix compile --warnings-as-errors`, `mix deps.get` with `mix.lock` | Scaffold agent |
| Domain/design | Typespecs, pure core, boundaries, state machine, supervision strategy, design gate | Elixir 1.20 type inference, code intelligence, design review | Design/spec critic agent |
| Implement | Vertical-slice modules, pure functions, OTP processes, durable writes | Compile/type feedback, `with`/pattern matching, tests | Implementer agent |
| Test/verify | ExUnit, doctests, property/failure-injection tests, receipts | `mix test`, doctests, optional Dialyzer, `hkit verify` | Verifier agent |
| Review | `ValidationVerdict` G0/G1/G2, risk class, AC traceability | Fresh-context review, deterministic checks | Reviewer + System-2 |
| Release/CI | `mix release`, `config/runtime.exs`, migrations/rollback, health/telemetry | CI required checks, release smoke, secret scan | Release/integrator agent |
| Runtime/ops | Telemetry, logs, traces, incident diagnosis | OTel/telemetry, Tidewave-style introspection (privileged) | Ops/observability agent (optional) |
| Docs | `@doc`/`@moduledoc`, doctests, README, ADR/spec, runbook | ExDoc, link/frontmatter/INDEX checks, docs review | Docs agent |
| Retro/dream | Learnings, guardrail/skill proposals, core issue drafts | SPEC-H60 mining, shadow/A-B | Retro/dream agent |

Evidence and limits:
- Elixir 1.20 (2026-06-03) adds gradual type inference, verified bugs and dead-code
  warnings; `mix compile --warnings-as-errors` is the cheapest gate. Dialyzer still adds
  whole-codebase success typing but is slower/noisier; keep it optional.
- ElixirLS MCP (opt-in) exposes `find_definition`, `get_environment`, `get_docs`,
  `get_type_info`, `find_implementations`, `get_module_dependencies`; docs pinned to
  `mix.lock` reduce stale API use.
- Tidewave Phoenix MCP exposes `project_eval`, SQL, logs, docs and source location on a
  running app. `project_eval` is privileged; never run untrusted model code in the main
  BEAM (SPEC-H62 sandbox).
- AutoCodeBench's Elixir result is confounded (translated pure-function tasks, not OTP);
  Gauntlet reports cold OTP/framework generation is weaker and repair loops help
  (pass@1 33.3% -> pass@repair 57.6% in the cited run). Framework-specific context and
  our own T7 eval matter more than benchmark rankings.
- Start with the SPEC-H62 small role set (intent clarifier/design, implementer,
  verifier, reviewer/integrator, docs, retro); split into stage-specialized agents only
  when T7 eval or review findings show a quality/token benefit.

## 2. JEV as a reviewer

- Existing E1 (`SPEC-H01`) already uses JEV System-1 (`Noul`/`Choice`/`Score`, ~150 ms
  claimed) as a cheap calibrated first pass, escalating to System-2 `G0/G1/G2` on low
  confidence, risk paths, diff bounds or anti-slop flags; offline `skip`/`escalate` is
  fail-closed and config is loaded from the base commit.
- Good uses: risk class triage, scope/claim groundedness, anti-slop risk, review depth,
  design-packet completeness, PR scorecard. It is not a replacement for compilers,
  tests, `hkit verify`, or human approval on critical/high risk.
- Requirements: calibrate against labeled PRs/designs before `blocking`; measure
  under-classification (critical/high -> low must be 0), JEV/System-2 agreement,
  escalation rate, latency and cost; model can only raise risk class; reviewer is
  independent/fresh context; findings must be concrete.
- Open: which JEV endpoint/model opencode provides today, its calibration data and
  whether it is local or remote; whether JEV runs on every PR or sampled low-risk PRs.

## 3. Documentation engine vs docs role (Tucupi)

Tucupi (`/Users/shibuka/Projetos/tucupi`, separate repo) is a local-first knowledge
compiler:
- deterministic fact extraction (`facts.jsonl` v1: services, endpoints, events, data
  entities, config/env, secrets, K8s/cloud, pipeline jobs, external docs);
- semantic graph (`business_rule`, `implements_rule`, `drift` with severity/confidence);
- OKF v0.3 Markdown bundle with Diátaxis/C4/arc42/SRE audiences, `index.md`, `log.md`,
  `llms.txt`, frontmatter with `sources`, `generated`, `verified`, `stale_after`,
  `x-tucupi-drift`;
- delivery via MCP/llms.txt; drift between code/infra/business; separate Rust extractor
  and Python compiler, server later.

Recommendation:
- Keep Tucupi as the separate documentation/knowledge engine. Do not reimplement its
  extractor, graph or drift in the workshop.
- Add a docs role in the ADLC that owns task-scoped docs in the same PR, checks
  links/frontmatter/INDEX/staleness and queries Tucupi via CLI/MCP when available.
- Code/specs in this repo stay authoritative; Tucupi pages are derived with provenance
  and verification status. A drift report opens a task; it does not auto-rewrite docs.
- MVP has no hard Tucupi dependency; V1/V2 can integrate via CLI/MCP. Open: which
  transport, which repo/branch, and whether agent-harness docs adopt OKF frontmatter.

## 4. Intent-first design gate

Owner requirement: understand the user's initial intent completely before design; then
produce design, functional/non-functional requirements, stack, milestones and tasks,
answer all open questions and pass JUDGE before creating implementation tasks.

Proposed flow (ADR-H12, SPEC-H61/62/65):
`intent_intake -> intent_understood -> design -> requirements -> judge -> tasks_defined
-> task_ready -> running -> verifying -> review -> done`.

- Intent clarifier produces `intent_contract` (goal, users, context, constraints,
  success, non-goals, assumptions, open questions); blocking questions need owner
  answers or explicit deferral.
- Design agent produces design, FR, NFR, stack, milestones, draft task breakdown and
  answers; it asks the human instead of guessing.
- JUDGE = deterministic checks + JEV System-1 + System-2 G0/G1/G2 + human for
  critical/high; PASS required before tasks are materialized/dispatched; FAIL/
  NEEDS_CHANGES loops back with bounded attempts and escalation.
- JEV as reviewer is a first pass; deterministic checks and System-2/human remain the
  authority.

## 5. Open questions

1. JEV endpoint/model availability, calibration labels and blocking threshold.
2. Which Elixir stage agents are separate agents vs role cards/profiles in the first
   slice; T7 eval task set and owner.
3. Tucupi integration transport/timing and docs taxonomy ownership.
4. Design packet template and JUDGE rubric for design (G0/G1/G2 adaptation); how many
   clarification rounds before escalation.
5. How milestones (MVP/V1/V2) are represented in the design packet and linked to tasks
   and metrics (SPEC-H63).
