---
type: Report
title: "Observability, Traces and Success Metrics — Research and Current State (2026-12-16)"
date: 2026-12-16
status: reference
rag_index: false
tags: [observability, opentelemetry, traces, metrics, evaluation, signals, talks, hkit]
related:
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H26-end-of-run-verify-gate.md
  - docs/specs/SPEC-H27-claude-llm-spans-and-agy-trace-id.md
  - docs/reports/trace-observability-fix.md
---

# Observability, Traces and Metrics — Research and Current State

Owner request (2026-12-16): observability, traces and metrics for each tool and each
milestone must be defined well; the result is
[ADR-H10](../adr/ADR-H10-observability-traces-and-metrics.md) (Proposed) and
[SPEC-H63](../apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md) (draft).

## 1. Talks that shape the design

### 1.1 Everything You Need To Know About Agent Observability (Raindrop, AI Engineer Europe 2026)

- URL: https://ai.engineer/talks/-aM2EDTiaMs-everything-you-need-know-about-agent-observability
- Golden datasets miss the long tail; production monitoring supplies the rest.
- Split **explicit signals** (tool error rate, latency, regenerations, cost — directly
  observable facts) from **implicit signals** (refusals, task failure, user
  frustration, laziness, wins — semantic interpretation).
- Prefer a binary issue definition ("did this issue occur?") over a generic 1–10
  quality score. Cheap regex signals are useful; classifier signals should track
  issue rates over time.
- Metadata must carry release identifiers (tool name, prompt version, model,
  experiment flag) so signals can be compared across cohorts.
- The trace/trajectory view shows the sequence and order of actions, not only the
  final result; clicking a span exposes inputs/outputs as evidence.
- Optional agent self-diagnostics ("report anything notable") are useful evidence
  but explicitly **not** an independent safety boundary.

### 1.2 LLM Observability, Evaluation, Experimentation Platform (Arize, AI Engineer Europe 2026)

- URL: https://ai.engineer/talks/JsCCrBF7F1g-llm-observability-evaluation-experimentation
- OpenTelemetry is the common trace foundation across models, frameworks and harnesses;
  source code shows what an agent *could* do, a trace shows which path it *actually* took.
- Observability + evaluation + experimentation: a fix for one example can create two or
  three regressions elsewhere, so changes need broader evidence than the motivating case.
- Evaluation scope is a separate choice from evaluation method:
  span (one component), multi-span (handoff/data correctness), trajectory (ordered
  actions), session (conversation/state across runs).
- Use deterministic checks first (valid JSON, schema, required fields); add the minimum
  set of checks that answers a question. Failed traces become datasets for experiments.

### 1.3 Mind the Gap (In your Agent Observability) (Microsoft, AI Engineer Europe 2026)

- URL: https://ai.engineer/talks/iOXM3zE-2dk-mind-the-gap-in-your-agent-observability
- Traces, evaluation and monitoring connect: trace-linked evaluations shorten the path
  from regression detection to diagnosis (for example a model change dropping a tool call).
- Evaluate task completion separately from relevance. Standard happy-path evals miss
  adversarial bypass attempts; add red-team/adversarial probes for guardrail policies.

### 1.4 Improving Agents is a Data Mining Problem (LangChain, AI Engineer World's Fair 2026)

- URL: https://ai.engineer/talks/improving-agents-is-a-data-mining-problem
- Loop: run → collect traces → curate data → run experiments → feed back into the
  harness/memory. Traces are the dense feedback; pass/fail alone does not explain failure.
- Long traces may exceed the reviewer context; treat a trace as an **external object the
  agent can query** instead of loading it whole into context.
- Trace judging can be calibrated with cheaper models (open models approached Opus
  quality at much lower cost on a legal benchmark); batch/drift must be checked.
- Metrics can be gamed; an agent can hill-climb a score without doing the intended work,
  so a score needs guardrails and checks on how it was achieved. An eval suite strongly
  shapes the behavior teams optimize for.

### 1.5 LangChain/LangSmith as a language-independent reference

Owner guidance (2026-12-16): LangChain is a good reference even though our stack is
Elixir/Rust. The patterns transfer; the runtime does not need to be Python/TS.

- Repos: https://github.com/langchain-ai (LangChain, LangGraph, Deep Agents, LangSmith
  SDKs). Use it as a design reference for tracing/eval structure, not as a dependency.
- Observability concepts: https://docs.langchain.com/langsmith/observability-concepts
  — runs ≈ spans, traces group runs for one operation, threads group multi-turn
  sessions, trajectories flatten a session into an ordered list. This matches the
  span/trace/session/trajectory scopes in SPEC-H63.
- Evaluation concepts: https://docs.langchain.com/langsmith/evaluation-concepts —
  offline datasets/examples for pre-deployment benchmark/regression/unit/backtesting;
  online evaluations for production monitoring and anomaly detection; failed traces
  become dataset examples.
- LangSmith Engine architecture:
  https://www.langchain.com/blog/how-we-built-langsmith-engine-our-agent-for-improving-agents
  — compact trajectory skeletons first, full trace on demand; issues with evidence
  traces, category, severity; propose an evaluator (code evaluator for structural
  failures, LLM judge for semantic failures) and test it on the evidence traces before
  proposing; propose regression assertions rather than full golden outputs; separate
  issue mining from the fix agent; update memory for future runs.
- Adopt these patterns in our terms: trajectory summaries + capability queries instead
  of loading full traces; concrete issue categories; code-evaluator-first + calibrated
  judge; test a proposed evaluator before adding it; separate dream/mining from PR
  implementation; owner-promoted dataset examples.

## 2. OpenTelemetry GenAI status (November 2026)

- GenAI semantic conventions moved to
  https://github.com/open-telemetry/semantic-conventions-genai (v0.1.0 released
  2026-11-21). All 268 stability markers were still **Development** at commit `633cbb0`
  in early November 2026; the conventions are not a stable schema yet
  (https://john-hodge.com/blog/opentelemetry-genai-semantic-conventions).
- Current agent/inference vocabulary includes `gen_ai.invoke_agent.client/internal`,
  `gen_ai.execute_tool.internal`, `gen_ai.plan.internal`, `gen_ai.invoke_workflow.internal`,
  `gen_ai.retrieval`; required attributes include `gen_ai.operation.name` and, for client
  calls, `gen_ai.provider.name`. `gen_ai.system` was renamed to `gen_ai.provider.name`
  (v1.37.0); analyzers should coalesce old and new names during the transition.
- `gen_ai.evaluation.result` (v1.38.0) attaches an evaluation name, score value/label,
  explanation and response correlation to a trace/span.
- Token metrics were reorganized; the old `gen_ai.client.token.usage` is replaced by
  per-call histograms and `gen_ai.client.inference.usage.*` counters. Do not sum both
  families; pick one or coalesce.
- Claude's OTel span docs follow the GenAI conventions at commit `e57c543` (September
  2026) and add `anthropic.*` attributes: https://platform.claude.com/docs/en/api/opentelemetry/spans.
- Implication: keep OTel as the interchange layer and a versioned internal attribute
  schema; do not let the unstable upstream names break metrics without an explicit map.

## 3. Current repository state

Already exists:

- `crates/hkit-core/src/otel.rs`: Sans-IO root `agent.task` spans, W3C
  `traceparent`/`tracestate`, OTLP JSONL export (`HKIT_OTEL_JSONL` /
  `.storage/harness/runs/<run_id>/trace.otlp.json`), `llm.call` GenAI attributes,
  `hkit.verify`, `tool.call`, `resource.profile`, `orca.*` attributes and `orcasess`
  tracestate seeding.
- `crates/hkit-core/src/metrics.rs`: `RunMetrics` over spans (tool/LLM counters, tokens,
  latency p50/p95, resource profile) and `crates/hkit-cli/src/run.rs` `verdict.json`
  (PASS only with spans, verify PASS and a valid receipt).
- `scripts/start_otelcol.ts` and `harness/otelcol/config.yaml`: optional collector sidecar
  that tails the run JSONL and forwards to a backend (Jaeger by default endpoint).
- `hook_events.jsonl` records `trace_id`; `SPEC-H27` tracks Claude `llm.call` spans and
  AGY hook `trace_id` (partially open).

Gaps this design closes:

1. **No workshop instrumentation yet:** no spans/events for intent, task, worker role,
   capability call, sandbox, code-mode script, escalation, human answer, dream or
   state projection; trace context across the orchestrator → worker → hkit Port boundary
   is not defined.
2. **`RunMetrics.success_rate` is misleading:** it is `spans with status OK / spans`,
   not task success. It must be separated from task/trajectory success before being used
   as a milestone success metric.
3. **No metric dictionary or milestone targets:** there are local experiment metrics
   (`tokens_per_change`, verify pass, deny rate) but not a per-tool definition with
   numerator/denominator, source, coverage and guardrails.
4. **No semantic signal/eval contract:** implicit signals, judge calibration, eval scope
   and failed-trace-to-dataset flow are not defined.
5. **No content, redaction and retention policy for traces:** spans must stay metadata-only
   with redacted artifacts referenced by hash; local-first and opt-in export.
6. **No linked trace/event contract:** SQLite events do not yet carry `trace_id`/`span_id`,
   so a trace cannot be joined to durable state and receipts deterministically.
