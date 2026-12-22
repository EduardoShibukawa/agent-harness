---
type: Spec
id: SPEC-H77
title: "Decision Ladder and Local Classifiers"
description: "Implements the cheapest-sufficient-intelligence ladder: deterministic policy first when sensible, free/local-trained classifiers for repeated decisions (model tier, owner-in-loop, risk, route/profile, task kind, stack), JEV/Cleff calibrated judge with escalation, and pure LLM last with guardrails, metrics and baseline-gated promotion."
rag_index: false
tags: [spec, workshop, decision-ladder, classifier, jev, cleff, routing, elixir, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/workshop-revamp.md
  - docs/vision/hkit-revamp.md
  - docs/vision/open-items.md
  - docs/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
updated: 2026-12-21T00:00:00Z
horizon: V2
adrs: [ADR-H03, ADR-H10]
status: draft
delivery: stub
acs:
  AC-1: "The decision ladder tries deterministic policy first when a rule is clear and cheap (never rigid or dumb false blocks); every decision logs layer, reason, confidence, route and trace ID, and errors fail closed."
  AC-2: "A free/local-trained classifier predicts repeated decisions (model tier frontier/middle/local, owner-in-loop, risk class, route/profile, task kind, stack/domain) from redacted observability/outcome data; versions are recorded, low confidence falls through, and no model is used before measured A/B."
  AC-3: "JEV/Cleff calibrated judge is used as the cheap middle layer with confidence thresholds and escalation to System-2 on uncertainty; verdicts record model, reason, confidence and escalated flag."
  AC-4: "Pure LLM is the last layer: calls are wrapped by clear ACs, guardrails, verifiers and baseline comparison; every LLM decision records its layer reason and cost, and cannot bypass deterministic gates."
  AC-5: "Classifier/judge training and promotion are baseline-gated: redacted dataset, fixed sample size, recomputable metrics and owner-approved promotion; external/network tools are optional consumers only."
---

# SPEC-H77 — Decision Ladder and Local Classifiers (planning draft)

> **Status:** draft. Planning only; implementation starts only after the owner approves.
> Tasks are sized for local qwen4 or pi + NVIDIA workers.

## 1. Context

- [INTENT-V2](../../../INTENT-V2.md) §2.3: deterministic when sensible → classifier (free or
  local-trained) → JEV/Cleff calibrated judge → pure LLM last. LLM is expensive but
  very good; guardrails, clear ACs and verifiers make it reliable.
- [Workshop vision](../../../vision/workshop-revamp.md): cheapest sufficient intelligence;
  [open-items](../../../vision/open-items.md) item 10.
- Existing anchors: `Workshop.Risk`, `Workshop.Intent.JudgeGate`, model profiles and
  JEV cascade from SPEC-H74 T04, metrics from SPEC-H74 T05, `Workshop.Eval.*`, hkit
  model capability catalog/profiles (optional CLI/JSON). Reuse them; do not duplicate.

## 2. Scope

In scope: decision ladder router + deterministic policy; redacted dataset and
free/local-trained classifier with versioning/confidence/fallback; JEV/Cleff adapter
with calibrated thresholds and System-2 escalation; LLM-last wrapper with audit,
metrics and guardrails; baseline-gated promotion of classifiers/judges.

Non-goals: training large models or fine-tuning LLMs (LoRA is a future INTENT);
network services by default; replacing deterministic gates with LLMs; classifier for
decisions without observable labels; changing hkit core (catalog read via CLI/JSON).

## 3. Design constraints

- Pure decisions (layer selection, thresholds, fallback) separate from I/O and model
  calls; tests use deterministic fakes, never the network; files `<= 750` lines.
- Classifier artifacts are small, versioned files under `.storage/` with a recorded
  training-data digest; data is redacted before training; no raw prompts/secrets.
- Every layer logs layer, reason, confidence, route, model and trace ID to the
  Workshop observability store; errors or low confidence fall through fail-closed.
- No classifier or judge is promoted without an A/B against the stored baseline and
  owner approval; external tools are optional OTLP/JSONL consumers only.
- No `Code.eval_*` of model input; no atom creation from external strings; `@spec` on
  public functions.

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | Decision ladder router + deterministic policy with audit fields and fail-closed errors | AC-1 | high | H74 T04, H74 T05 |
| T02 | Local classifier: redacted dataset, versioned artifact, predict API, confidence/fallback | AC-2 | high | T01, H74 T05 |
| T03 | JEV/Cleff adapter: calibrated thresholds, verdict fields, System-2 escalation | AC-3 | high | T01, H74 T04 |
| T04 | LLM-last wrapper: AC/guardrail/verifier/baseline wrapping, audit + cost metrics | AC-4 | high | T01, T02, T03 |
| T05 | Baseline-gated promotion: redacted dataset, fixed sample, recomputable metrics, owner approval | AC-5 | medium | T02, T03, T04 |

## 5. Verification

Per-task `done_when` (`mise run workshop:check`); spec closes with
`mise run workshop:check`, `mise run cavaco:check`, and
`hkit verify --diff --ratchet --layer all --repo .`; JUDGE runs after implementation
on the final tree. Classifier/judge decisions stay measurable against the baseline.
