---
type: Spec
id: SPEC-H61
title: Orchestrator and ADLC Boundary — Intent to Deploy with Trust Verification
description: "Defines the boundary between the harness and a future orchestrator/ADLC project, and the draft loop from intent to deploy: spec, dispatch, deterministic verification, independent review, autonomy-gated merge, observation and learning with receipts and decision traces."
rag_index: false
tags: [spec, orchestrator, adlc, sdlc, verification, trust]
related:
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/reports/2026-12-16-harness-and-adlc-research.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/reports/2026-12-16-conversation-decisions-and-open-questions.md
  - docs/reports/2026-12-16-open-questions-round2.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-web-research-addendum.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
horizon: V2
adrs: [ADR-H07, ADR-H08, ADR-H09, ADR-H10, ADR-H11, ADR-H12]
status: active
delivery: partial
delivery_note: "T03/T04 missing"
acs:
  AC-1: "The layer boundary is documented: harness owns deterministic checks and receipts; orchestrator selects agents/models/profiles, orders work and handles failure; ADLC owns intent, evidence policy, decision traces, autonomy level and learnings."
  AC-2: "The intent-to-deploy loop is specified end to end with inputs, outputs, owner and gates: intent clarification -> design/FR/NFR/stack/milestones/draft tasks -> JUDGE -> dispatch -> implement -> verify -> independent review -> merge decision -> observe -> learn."
  AC-3: "Trust rules are mandatory: evidence bound to the artifact (hash), verifier/reviewer separate from implementer, append-only decision records, bounded waits, one ordered commit path, a receipt per action, risk-tiered CI/review, and the inverse trust pyramid order (codebase and static checks before prose and human review)."
  AC-4: "Autonomy levels L1-L4 are tied to measured outcomes (regret-free merge rate, reverts, follow-up fixes) and risk classes critical/high/medium/low; promotion requires evidence, not a single demo."
  AC-5: "The orchestrator talks to the harness only through CLI/config/receipt interfaces; the harness core does not import or depend on orchestrator or ADLC modules."
  AC-6: "Repeated failures feed back as a harness guardrail or a scoped project memory/skill with provenance, or as a core issue draft per SPEC-H60; no silent threshold changes."
---

# SPEC-H61 — Orchestrator and ADLC Boundary

> **Status:** Active. Round-4 decisions (2026-12-16) and the V1-S3 boundary
> tests are recorded (see [V1 milestone prep](../../../reports/2026-12-18-v1-milestone-prep.md)).

## 1. Context and terminology

Two popular meanings of ADLC:
- **Agent Development Lifecycle:** build, test, deploy and monitor an agent.
- **Agentic Development Lifecycle** (also called agentic SDLC): agents execute the
  development lifecycle while humans set intent, boundaries and review.

Owner decision (2026-12-16): this repository uses **agentic development lifecycle
(ADLC)**; the first meaning still applies to the agents themselves.

Boundary evidence from the 2026-12-16 research:
- harness, framework, runtime and orchestrator are different concerns; orchestration is
  narrower than the harness;
- a harness cannot fix a missing objective; tests do not reward maintainability;
- autonomy is earned through measured outcomes, not granted upfront;
- specs are the durable source of intent, and decision traces preserve why a change was
  made.
- Lauren Tan's [All Code Is Slop (Except Mine)](../../../reports/2026-12-16-lauren-tan-reference.md):
  trust comes from investing in the agent environment; the inverse trust pyramid puts
  codebase design and static analysis above verification, prose and human review; code
  is memory, so old examples must be cleaned; do not automate a bad loop.

## 2. Layer ownership

| Layer | Owns | Must not do |
|---|---|---|
| Harness (`hkit`) | Deterministic checks, context delivery hooks, tool execution guards, receipts, fail-closed verification | Choose model/autonomy, edit specs, open PRs/issues |
| Orchestrator / agents | Task ordering, model and profile choice, worker/judge dispatch, sandbox lifecycle, retries and limits, circuit breakers | Trust a worker's self-report, bypass deterministic gates, store durable truth only in memory |
| ADLC / SDLC | Intent and specs, acceptance criteria, evidence policy, review rules, decision traces, autonomy level, learnings | Direct tool execution, silently lower thresholds, edit core |

Dependency direction: ADLC/SDLC -> orchestrator/agents -> harness. One way only;
no reverse call, callback or shared type crosses the boundary.

### 2.1 Coupling contract (AC-5)

The orchestrator couples to the harness only through three interfaces:

- **CLI:** invoke `hkit` subcommands (`hkit verify`, `hkit hook`, `hkit intel`,
  ...) as separate processes with structured arguments — never an in-process
  library call.
- **Config:** declare project contracts in `harness.yaml` and the per-project
  profile/skills surfaces of SPEC-H59; the harness reads config, never the
  orchestrator's state or modules.
- **Receipt:** consume the fail-closed JSON receipts (`.storage/receipts/*`)
  emitted by `hkit verify`/`hkit hook` as the only proof a check ran. A worker
  self-report is never evidence.

`crates/hkit-core/**` stays Sans-IO and does not import, link against or depend
on orchestrator or ADLC modules. A capability API is a future contract owned by
SPEC-H62; this slice documents the boundary only and implements no capability
API.

## 3. Draft loop (intent to deploy)

1. **Intent clarification:** understand the user's initial intent completely (it may
   have more or less context). Produce an `intent_contract`: goal, users/stakeholders,
   context, constraints, success criteria, non-goals, assumptions and open questions.
   Blocking questions need owner answers or explicit deferral; design does not start
   while a blocking intent question is open (ADR-H12).
2. **Design and requirements:** a design agent produces design (architecture, contracts,
   state/data, failure modes, security, observability, VSA slices), functional
   requirements (FR), non-functional requirements (NFR), stack/tooling choices
   (`mise`/`bun`/Elixir where relevant), milestones, draft task breakdown with ACs and
   recipes (SPEC-H66), and answers to every open question. It asks the human instead of
   guessing.
3. **JUDGE gate:** deterministic checks + JEV System-1 first pass + System-2 `G0/G1/G2`
   (and human for critical/high or unresolved conflicts) review the design packet. Only
   `PASS` materializes tasks (`tasks_defined`) and allows dispatch; `FAIL`/
   `NEEDS_CHANGES` loops back to design/intent with bounded attempts and escalation.
4. **Dispatch:** orchestrator picks worker model, harness profile (SPEC-H59), context
   package, sandbox and budget; writes an immutable task record linked to intent/design/
   FR/NFR/milestone/AC/risk class.
5. **Implement:** worker runs inside harness guardrails; fast compile/type/lint/test
   feedback is a dev aid, not acceptance evidence (SPEC-H66 §3.2).
6. **Verify:** deterministic gates (build, tests, lint, ratchet, structural checks) and
   AC recipes with receipts and hashed output; no marker files; independent verifier.
7. **Review:** independent session/agent (different family when practical) checks spec,
   rules, design and risk class; findings return to implementation with a capped loop.
8. **Merge decision:** merge only at the allowed autonomy level and risk class; human
   gate until measured outcomes support raising it; CI/CD and auto-merge policy in
   SPEC-H64.
9. **Observe:** production/usage outcomes, reverts, follow-up fixes, cost and tokens per
   solved task; traces/metrics per SPEC-H63.
10. **Learn:** retro turns recurring failures into a guardrail, a scoped memory/skill or
    a core issue draft (SPEC-H60), with provenance; post-merge failures become
    regression tests/evals and next-session context (SPEC-H64 §5).

## 4. Mandatory trust verification rules

These rules are mandatory for every slice; none is optional when its condition
applies. A slice that cannot satisfy one stays at a lower autonomy level.

- Evidence is produced by deterministic commands and bound to the artifact (hash of
  output, not a claim).
- Verifier and reviewer are separate from the implementer; fresh context; different model
  family when practical.
- State transitions and approvals are append-only; one ordered commit path; every wait is
  bounded; every action has a receipt.
- Autonomy increases only from measured outcomes: regret-free merge rate, reverts,
  follow-up fixes, compared between agent-written and human-written changes.
- Orchestration failures use data contracts, circuit breakers and compensation/rollback
  where side effects exist.
- A recurring agent failure is a harness/ADLC bug: fix the gate or context, not the
  output.
- Follow the inverse trust pyramid: when a correction recurs, first change the codebase
  or API, then add a static check, then runtime/formal verification; prose and human
  review are the last layers. Remove deprecated examples so the next agent does not copy
  them.
- Do not automate a bad loop: merge automation and factory triggers start only after the
  inner write-verify-revise loop is measured as reliable.
- Code-mode tooling, durable state, escalation packets and the human PR review contract
  are specified in [SPEC-H62](../../workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md); harness
  verification stays in Rust, and untrusted agent code never runs in the main BEAM.
- Every code slice follows vertical slices (ADR-H09); deviations from best practices need
  a written performance reason.
- CI/CD, required checks, merge queue, auto-merge policy, post-merge learning and
  agent-run setup are specified in [SPEC-H64](../../workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md);
  risk classification, JEV first-pass review, specialized Elixir agents and the docs
  role are in [SPEC-H65](../../workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md); AC
  recipes and Definition of Done are in
  [SPEC-H66](../../hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md).
- Documentation engine stays separate: Tucupi owns repo-wide knowledge compilation
  (facts/OKF/drift/MCP); the workshop docs role owns task-scoped docs and consumes
  Tucupi via CLI/MCP when available (SPEC-H65 §4).

### 4.1 Autonomy levels and risk classes

| Level | Meaning | Default use |
|---|---|---|
| L1 Assisted | Agent proposes/plans only; human writes or approves every change and merge | Critical always; high risk in MVP |
| L2 Supervised | Agents implement, verify and open a PR; human reviews and merges each change | Normal code (start here); high risk in V1 with human approval (never auto-merge) |
| L3 Auto-merge low-risk | Agents auto-merge pre-approved low-risk classes after deterministic gates and independent review, with sampling | Only after the inner loop is measured (V1 pilot after W2 + owner approval) |
| L4 Delegated | Agents own end-to-end merge/deploy for a defined scope; humans set intent, budgets and audits | Only after sustained measured outcomes and an explicit decision |

Risk classes: **critical** (secrets/auth/payments, deletes/migrations, release/deploy,
CI workflows/rulesets, `harness.yaml`, `schemas/**`, `crates/hkit-core/**`, guardrails,
protected paths, policy/gate docs `docs/specs/**`/`docs/adr/**`/`VISION_AND_MVP.md`/
`AGENTS.md`/`CONVENTIONS.md`, `mise.toml`, irreversible actions), **high** (core runtime,
public API/contracts, cross-slice, new dependency, large diff, risk paths), **medium**
(normal slice code/refactor/tests without high triggers), **low** (non-policy docs,
comments, formatting, generated docs; additive tests only without deleting/skipping/
weakening tests or touching protected suites). Deterministic rules set the floor; JEV/
System-2 may raise but never lower it; unknown is high; owner overrides are recorded
decision events. MVP starts at L1 for critical/high risk and L2 for normal code; V1
moves high to L2 with human approval and never auto-merge. No auto-merge in MVP; V1 may
enable low-risk L3 auto-merge only after W2 targets and owner approval (SPEC-H64);
critical/high never auto-merge.

## 5. Repository placement (proposed by ADR-H07)

- Harness stays at current paths.
- Future sibling projects: `projects/orchestrator/` and `projects/adlc/`, each with its
  own `AGENTS.md`, README, tests and `mise` task.
- Orchestrator language is **Elixir** (ADR-H08), called by CLI/JSON to the Rust harness;
  ADLC/other projects stay open; a new Rust crate needs an ADR.

## 5.1 Workshop interface (proposal, 2026-12-20)

The workshop is one Elixir/OTP service (ADR-H08). Development keeps `mix workshop.*` from `projects/orchestrator/`. The user-facing path (see [ARQ-H04](../../../architecture/ARQ-H04-workshop-interfaces-and-server.md)):

1. **Single CLI `workshop`** (escript/release): same operations as the mix tasks (`agent`, `orchestrate`, `setup`, `gate`, `docs`, `metrics`, `answer`, `channel`), no Mix at runtime, JSON output, fail-closed exit codes (0 ok, 1 FAIL, 2 usage).
2. **Local daemon `workshop serve`**: one owner-run process on a Unix domain socket (`0600`) that keeps `Orchestrator`, `Tasks.Supervisor`, `EventLog` and waiters alive across commands; methods `submit`, `status`, `inbox`, `wait`, `cancel`, `answer`, `merge.recorded`, `metrics`, `ping`.
3. The CLI uses the daemon when present, otherwise runs one-shot.

Invariants stay: local socket only, owner token for writes, dispatch tokens for agents (like SPEC-H67), no push, no auto-merge, redaction before write, fail-closed exit codes. Implementation phases are in ARQ-H04; this is V1 scope and adds no AC to this spec yet.

## 6. Acceptance Criteria

- **AC-1:** Layer boundary documented with owner and forbidden actions.
- **AC-2:** Loop specified end to end with inputs, outputs, owner and gates.
- **AC-3:** Trust rules mandatory as listed in section 4.
- **AC-4:** Autonomy L1-L4 tied to measured outcomes.
- **AC-5:** Harness coupling only through CLI/config/receipt interfaces; `hkit-core` does not import or depend on orchestrator or ADLC modules; no capability API implemented here.
- **AC-6:** Repeated failures feed back through SPEC-H60; no silent threshold changes.

## 7. Open questions

> **Resolved 2026-12-16 (round 4):** Q8/Q13/Q14/Q15 and the SPEC-H64/H65 items above — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

Resolved on 2026-12-16: the orchestrator language is Elixir directly (ADR-H08, no
TypeScript/Python prototype); code-mode tooling replaces a free REPL (SPEC-H62); all
code uses vertical slices with performance-only exceptions (ADR-H09).

Resolved on 2026-12-16 (round 2, [report](../../../reports/2026-12-16-open-questions-round2.md)):
- ADLC means agentic development lifecycle / agentic SDLC; working runtime name stays
  workshop/oficina.
- One Elixir/OTP service first; scripts and Orca automations call it through CLI/API.
- First slice is the Elixir workshop slice (SPEC-H62 §8); tasks are defined in the
  round 2 report and `projects/orchestrator/` is created when the design set is
  validated (ADR-H07 accepted).
- State, sandbox, escalation caps, Elixir baseline/eval and dream ownership are
  answered in the round 2 report.

Resolved on 2026-12-16 (round 3): CI/CD uses GitHub PRs with required checks and merge
queue/up-to-date fallback, `mise`/`bun` toolchain, risk-tiered review with JEV first
pass + System-2 escalation, low-risk auto-merge only after W2 + owner approval, and
agent-run setup with owner confirmation (ADR-H11/SPEC-H64/65). Intent-first design gate
with design agent and JUDGE before task materialization (ADR-H12). Docs engine stays
separate (Tucupi); docs role is part of ADLC (SPEC-H65).

Still open: exact capability API surface (Q8), daily Orca scout bot (Q13), dream
scheduling (Q14), final doc acceptance after validation (Q15), GitHub plan/merge-queue
availability and exact required-check list (SPEC-H64 §10), JEV endpoint/calibration and
Tucupi integration transport (SPEC-H65 §8).
