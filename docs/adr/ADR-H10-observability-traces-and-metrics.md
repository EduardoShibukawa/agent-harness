---
type: ADR
id: ADR-H10
title: "Observability, Traces and Metrics for the Harness and Workshop"
description: "Chooses local-first OpenTelemetry/OTLP traces, append-only event log as source of truth, metadata-only spans with redacted content references, explicit signals before calibrated semantic signals, and versioned metrics with fail-closed promotion."
rag_index: false
tags: [adr, observability, opentelemetry, traces, metrics, evaluation, workshop, adlc]
related:
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-web-research-addendum.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
status: Accepted
deciders: [owner]
---

# ADR-H10 — Observability, Trace and Metric Contract

- **Status:** Accepted (2026-12-16, round 4)
- **Related:** [ADR-H08](ADR-H08-elixir-workshop-runtime.md),
  [ADR-H09](ADR-H09-vertical-slice-architecture.md),
  [ADR-H11](ADR-H11-ci-cd-auto-merge-risk-and-learning.md),
  [ADR-H12](ADR-H12-intent-first-design-gate-and-judge.md),
  [SPEC-H61](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md),
  [SPEC-H62](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md),
  [SPEC-H63](../apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md),
  [SPEC-H64](../apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md),
  [SPEC-H65](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md),
  [SPEC-H66](../apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md),
  [Observability research](../reports/2026-12-16-observability-and-metrics-research.md)

## Context

1. Observability, traces and success metrics are a first-class requirement for the
   workshop/orchestrator/ADLC, not an afterthought. The owner asked to define what
   success means for every tool and milestone and how to measure it.
2. Research (four AI Engineer talks and the OpenTelemetry GenAI status) says:
   - traces show the path actually taken; evals/code alone cannot (Arize);
   - explicit signals (errors, latency, retries, cost) and implicit signals (task
     failure, refusals, frustration) are both needed, with binary issue definitions
     and cheap signals first (Raindrop);
   - trace-linked evaluations and adversarial probes close the detection-to-diagnosis
     gap (Microsoft);
   - trace mining turns execution data into eval datasets and harness changes, and
     long traces must be queried as external objects (LangChain);
   - OpenTelemetry GenAI conventions are the interchange layer but remain Development
     and change names; the repo needs a versioned mapping (OTel GenAI repo, Nov 2026).
3. The existing `hkit` already emits OTLP JSONL (`agent.task`, `llm.call`, `tool.call`,
   `hkit.verify`, `resource.profile`) and aggregates `RunMetrics`, but it has no
   workshop spans, metric dictionary, milestone targets or semantic signal/eval contract.
   `RunMetrics.success_rate` is currently span-OK ratio, not task success.
4. The repo rule is fail-closed, deterministic evidence, local-first state in
   `.storage/`, no secrets/PII, and vertical slices (ADR-H08/H09).

## Decision

1. **One evidence model, two linked stores.** The append-only event log (SQLite) is the
   durable source of truth for state, decisions and receipts. OpenTelemetry traces are
   the execution record (what ran, in which order, with what cost). Every event carries
   `trace_id` and (`span_id` when available); every span/event gets a stable correlation
   ID. Neither store silently replaces the other.
2. **OpenTelemetry as interchange, own schema versioned.** Export OTLP JSONL
   (`HKIT_OTEL_JSONL` / `.storage/orchestrator/traces/` first, optional Jaeger/Phoenix via
   the collector sidecar). Keep a repo-owned attribute schema with a version and a
   mapping to OTel GenAI spans (`invoke_agent`, `execute_tool`, inference/chat,
   `gen_ai.evaluation.result`). Coalesce `gen_ai.provider.name`/`gen_ai.system` and old/new
   token metrics; never sum both generations. No custom telemetry backend.
3. **Trace hierarchy:** one trace per task attempt; `workshop.intent`/`workshop.task`
   spans parent the child `agent.task`, `llm.call`, `tool.call`, `workshop.capability`,
   `workshop.code_mode`, `workshop.sandbox`, `workshop.escalation`, `hkit.verify` and
   `workshop.dream` spans. W3C `traceparent`/`tracestate` crosses orchestrator → worker →
   `hkit` via env/Port. Intent-level correlation uses `workshop.intent_id` and span links,
   not one multi-day trace. Retries link to the previous attempt.
4. **Metadata-only spans; content by redacted artifact hash.** Spans carry IDs, counts,
   timings, tokens, cost, statuses, risk class, model/profile/role, hashes and
   repo-relative paths. Prompts, outputs, diffs and logs stay in redacted artifacts
   referenced by hash/ID; secrets/PII are redacted before export. No raw Bronze content,
   no credentials, no env dumps in attributes. Local files are the default; external
   export is opt-in.
5. **Metric contract, not vague dashboards.** Every metric has name, unit, numerator,
   denominator, source, collection point, owner, coverage rule and guardrail. Success is
   defined per tool and per milestone in SPEC-H63. Deterministic sources (events,
   receipts, verify verdicts, OTLP counts) are mandatory; a metric with coverage below
   its rule is `insufficient_data`, not success. `RunMetrics.success_rate` is renamed to
   `span_ok_rate`; task/trajectory success is a separate metric.
6. **Explicit signals first; semantic signals calibrated.** Start with deterministic
   signals (error/timeout rate, retries, latency, tool failures, verify pass/fail, hook
   denials, sandbox denials, escalation queue, tokens/cost, token/verification share).
   Semantic issue signals use binary definitions; regex/deterministic checks first,
   classifiers/LLM judges only when calibrated against a labeled golden set; agent
   self-diagnostics are evidence, never a safety boundary. Evaluations attach to spans
   via the GenAI evaluation event/attributes and use the smallest scope that answers the
   question (span, multi-span, trajectory, session).
7. **Milestone promotion is fail-closed.** A milestone (W0–W4 in SPEC-H63, and existing
   repo horizons) advances only when its mandatory metrics meet their targets, coverage
   is sufficient, and no guardrail metric (security, secrets, irreversible actions,
   unapproved high-risk changes, auto-merge outside the allowed level) is breached.
   Threshold changes are recorded decisions. Agents cannot change their own targets.
8. **Trace-as-external-object and eval feedback.** The dream/retro loop queries indexed
   traces/events and receives compact results plus artifact references; it does not load
   whole long traces into context. Failed traces can become eval datasets only after
   redaction. Optimization checks the method (guardrail/audit) as well as the score.
9. **First slice cost is small.** Instrumentation is part of T2–T6 in SPEC-H62; hook
   latency budget (`< 50 ms` p95) and fail-closed decisions are not weakened. No new
   service, daemon, dashboard or alert requirement in W1; local JSONL + derived metrics
   projection first.

## Consequences

- Every action and state transition is traceable from intent → task → worker → tool/model
  → verify receipt → escalation → human decision; duplicate/false metrics are harder.
- New schema/version obligations: attribute allowlist and metric definitions must be
  updated with behavior changes; old traces keep their version.
- Trace storage grows; metadata traces are small, content artifacts need redaction and a
  retention policy (default proposal: raw artifacts 30 days, events/receipts/rollups
  longer; final values in SPEC-H63).
- Instrumentation adds work to slices; it must stay inside the existing performance
  budget and must not change hook/verify decisions.
- Semantic classifiers/judges are opt-in and can miss issues; the design keeps them
  separate from deterministic gates and requires calibration and audit.

## Non-goals

- A custom observability database, always-on collector service or hosted vendor lock-in.
- Sending raw prompts, transcripts, secrets or Bronze data in span attributes.
- Promoting autonomy or milestones from a single model-judge score or self-report.
- Replacing receipts/event log with traces (receipts remain the verification authority).
- Auto-modifying thresholds, targets or guardrails from the dream loop.

## Open questions

Tracked in [SPEC-H63](../apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md) §9: default
backend and retention days; whether to adopt OpenInference on top of OTel; exact W2/W3/W4
numeric targets; semantic judge model/budget; audit sample cadence; metric schema
migration for `span_ok_rate`.
