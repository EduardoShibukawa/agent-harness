---
type: Spec
id: SPEC-H27
title: Claude LLM Spans and Antigravity Hook trace_id
description: "Placeholder for the two telemetry gaps carried from the SPEC-H24 Non-Goals, which SPEC-H25 and SPEC-H26 deferred again: `llm.call` spans with token usage for Claude sessions, and `trace_id` on antigravity hook events. Not yet specified or reviewed."
rag_index: false
tags: [spec, otel, claude, antigravity, telemetry]
related:
  - docs/specs/SPEC-H24-install-portability-and-trace-attribution.md
  - docs/specs/SPEC-H26-end-of-run-verify-gate.md
created: 2026-11-27T19:00:00Z
updated: 2026-11-27T19:00:00Z
horizon: V2
adrs: []
status: draft
acs: {}
---

# SPEC-H27 — Claude LLM Spans and Antigravity Hook `trace_id` (draft)

> **Status:** placeholder. It was split from SPEC-H26 to keep that spec small (memory `spec-review-loop-cap`). It needs evidence, ACs and a cross-model review before any task exists.

## 1. Gaps

1. **Claude sessions emit no `llm.call` spans or tokens.** The Claude hooks see tool calls but not model calls, so per-call metrics need the session transcript, read at stop (SPEC-H24 §4).
2. **Antigravity hook events carry no `trace_id`**, so their tool spans cannot be joined to a run trace. This is the P2 from the 2026-11-24 report (SPEC-H24 §4).

## 2. Open questions (to answer before ACs)

- Claude transcripts are Bronze, which is READ-ONLY. Only a read path through the Bronze read list is allowed.
- Does antigravity expose a stable conversation id in the hook payload, one that can seed the trace id the way `ORCA_RUN_ID` does for opencode?
