---
type: Spec
id: SPEC-H74
title: "Workshop V2 — Local Server, Pipeline Stages, hkit Bridge, Observability and Evals over the Agent"
description: "Turns Workshop into the owner's layer over the Agent app: Unix-socket local server, INTENT/SPEC/TASKS/JUDGE/VERIFIER/BASELINE extensions with day-1 baseline gate, JEV cascade and local-first model profiles, optional hkit CLI/JSON bridge with trace propagation, full observability and Workshop-owned evals."
rag_index: false
tags: [spec, workshop, elixir, pipeline, judge, verifier, baseline, observability, evals, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/workshop-revamp.md
  - docs/vision/open-items.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/specs/SPEC-H73-minimal-agent-product.md
updated: 2026-12-21T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09, ADR-H10]
status: draft
delivery: stub
delivery_note: "Judge is fail-closed; other parts are still stubs"
acs:
  AC-1: "Workshop depends on apps/cavaco by path and uses only its public API and extension points; workflow extensions (AGENTS.md, skills, rules, subagents, commands, tools) load through the Agent; existing state, escalation, sandbox, risk and AC-verifier tests stay green."
  AC-2: "The local OTP server is primary over the Unix socket (JSON lines: submit, status, inbox, stream, answer, cancel), owner-only and fail-closed; Mix tasks are thin clients; errors are logged and returned to clients; HTTP/protobuf stays deferred with a written decision."
  AC-3: "Pipeline stages INTENT/SPEC/TASKS/JUDGE/VERIFIER/BASELINE are pluggable extensions with a fixed fail-closed contract; the baseline gate is on from day 1 (first real run seeds it; any later drop fails); JUDGE runs a cheap calibrated first pass + System-2 escalation; models are chosen local-first from the hkit catalog with budget/normal/fast profiles."
  AC-4: "The hkit bridge is an optional CLI/JSON extension: it passes TRACEPARENT, reads hkit JSON/receipts, and skips or falls back when hkit is absent; hkit is never a compile-time or runtime-start dependency."
  AC-5: "Observability is complete: SQLite event log as source of truth; metrics for tokens, cost, wall time, steps, tool failures, retries, compactions, judge verdict/reason/confidence/escalation, verifier result, baseline drop, escalation rate, overrides, skill usage and error classes; redaction before persistence; shared hkit contract (traceparent, local OTLP JSON, versioned schemas)."
  AC-6: "Evals are a Workshop extension: runner, fixed datasets, hidden deterministic checks + judge cascade, fixed sample size before keep/drop, redacted records and anti-score-gaming guardrails; failed runs feed eval cases and baselines; one trace ID links event log, eval record and baseline; external tools are optional OTLP/JSONL consumers."
  AC-7: "The first dogfood slice runs the pipeline on this repo's own SPEC/TASKS, shows evidence to the owner, and a planted regression fails the baseline gate; selected models (local qwen4 or pi + NVIDIA) are recorded."
---

# SPEC-H74 — Workshop V2: Owner Layer over the Agent (planning draft)

> **Status:** draft. Depends on SPEC-H73. Planning only; implementation starts only after
> the owner approves. Tasks are sized for local qwen4 or pi + NVIDIA workers.

## 1. Context

- [INTENT-V2](../../../INTENT-V2.md) §2.1, §4.3 and [workshop vision](../../../vision/workshop-revamp.md):
  Workshop is the owner's workflow layer, a local OTP server, with observability as the
  top requirement and evals as an extension.
- Existing pieces to reuse: SQLite event log, `Workshop.Channel.Broker` + Unix socket
  `mix workshop.channel serve`, `Workshop.Eval.Runner`/`Recorder`, trace/span, intent
  modules, sandbox, risk/escalation, AC verifier. Do not duplicate them.
- `Workshop.Extensions` has `:agent_prompt`, `:agent_result`, `:tool_defs` today;
  `:tool_execute` and loading extension scopes are missing.

## 2. Scope

In scope: Agent path dependency; Unix socket server protocol; workflow extension
loaders; optional hkit bridge; pipeline stage contract; baseline day-1 gate; JEV judge
cascade; local-first model selection; observability metrics/export; evals extension;
dogfood vertical slice.

Non-goals: web UI (separate open INTENT); HTTP/SSE/protobuf transports (later when a
client needs them); Rustler NIF in this phase; auto-merge; editing Agent core; hkit
core changes (SPEC-H75); autonomous intake/plan review/diagram specs (SPEC-H76);
decision ladder/classifiers (SPEC-H77).

## 3. Decisions carried into this spec

- Transport: Unix socket first, JSON lines; other transports later with a measured need.
- Baseline: on from day 1; first real run seeds; any later drop fails the gate.
- JUDGE: JEV-as-Judge, cheap calibrated first pass + System-2 escalation; never cheap
  self-review; fail closed.
- Model selection: capability tier (`frontier`/`middle`/`local`) and routing profile
  (`budget`/`normal`/`fast`) are separate axes (SPEC-H59 mapping); local first; save
  tokens.
- Shared observability contract is data only: traceparent, local OTLP JSON, versioned
  schemas, redaction.

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | Workshop depends on `apps/cavaco` by path; public API only; tests green | AC-1 | high | H73 T06, H73 T09 |
| T02 | Unix socket server protocol + owner auth + thin mix tasks | AC-2 | high | T01 |
| T03 | Workflow extension loaders via Agent + optional hkit bridge with TRACEPARENT and fallback | AC-1, AC-4 | high | T01, H73 T06, H73 T07 |
| T04 | Pipeline stage extension contract, baseline day-1 gate, JEV cascade, local-first model profiles | AC-3 | high | T03 |
| T05 | Observability event/metric schema, redaction, client errors, OTLP export | AC-5 | high | T02 |
| T06 | Evals extension: failed-run dataset cases, sample size, guardrails, trace links | AC-6 | medium | T04, T05 |
| T07 | Dogfood slice on own SPEC/TASKS + planted regression fails baseline gate | AC-7 | high | T04, T06 |

## 5. Verification

Per-task `done_when`; spec closes with `mise run workshop:check`, `mise run cavaco:check`,
`hkit verify --diff --ratchet --layer all --repo .`; the dogfood slice stores evidence
and baseline under `.storage/`; JUDGE runs after implementation on the final tree.
