---
type: Spec
id: SPEC-H68
title: "Agent Runtime — built-in agent with ADLC compatibility (replaces external CLI dependency)"
description: "A small built-in agent runtime that uses the model API directly and executes tools via the capability API, with tracing. Keeps compatibility with external agents (pi/codex) via the same adapter."
rag_index: false
tags: [spec, agent, runtime, adlc, workshop, v1]
related:
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H67-agent-communication-channel.md
created: 2026-12-18T00:00:00Z
updated: 2026-12-18T00:00:00Z
horizon: V1
status: active
delivery: implemented-unverified
acs:
  AC-1: "The agent calls the model API (OpenAI-compatible) using a key from env/Keychain, with no external CLI dependency."
  AC-2: "Tool calls go through the capability API with receipts; read before write/exec."
  AC-3: "Each step emits a trace span (workshop.agent) with allowlisted attributes."
  AC-4: "The agent runs a task to completion or escalates with a packet; no silent hang."
  AC-5: "External agents (pi/codex) still work via the same adapter interface."
---

# SPEC-H68 — Agent Runtime (V1)

> **Status:** Active.

## 1. Problem

The eval kit and broker depend on external CLIs (pi, codex). These are slow, hang, and need
different flags. A built-in agent gives control, tracing and no external dependency.

## 2. Goals (V1)

1. Call the model API directly (OpenAI-compatible endpoint).
2. Execute tools via the capability API (read/write/exec) with receipts.
3. Emit trace spans per step (SPEC-H63).
4. Run to completion or escalate with a packet; bounded steps/time.
5. Keep external agent compatibility via the same adapter.

## 3. Non-Goals (V1)

1. Multi-agent chat or external membership (V2).
2. Auto-merge or core edits.
3. Replacing the broker; the agent uses the broker for sandbox jobs.

## 4. Design

- Model client: HTTP to OpenAI-compatible endpoint, key from env/Keychain.
- Tool loop: send prompt, receive tool calls, execute via capability API, return results.
- Tracing: `workshop.agent` span with attributes `model`, `step`, `tool`, `status`.
- Escalation: if step cap or budget exceeded, emit escalation packet.
- Adapter: same interface as external agents (command + timeout + progress).

## 5. Verification

1. `mix test test/workshop/agent/*_test.exs` (AC-1..AC-4).
2. Eval task run with built-in agent completes and writes a record.
3. `mix workshop.metrics --json` -> span_completeness=1.0.
4. External agent still works via adapter (AC-5).
