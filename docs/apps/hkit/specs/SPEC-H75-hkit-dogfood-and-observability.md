---
type: Spec
id: SPEC-H75
title: "hkit Dogfood Baseline, Local Install, Shared Observability and Per-Stack Craft"
description: "Decouples hkit for local install and any-repo use, makes hkit dogfood on this repo the first baseline with a fail-closed drop gate, emits the shared observability contract (traceparent, local OTLP JSON, redacted receipts, versioned schemas) and records recomputable metrics; adds per-stack craft and mise/bun guardrails."
rag_index: false
tags: [spec, hkit, rust, dogfood, baseline, observability, install, mise, bun, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/hkit-revamp.md
  - docs/vision/open-items.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H72-monorepo-harness-config.md
updated: 2026-12-21T00:00:00Z
horizon: V2
adrs: [ADR-H07, ADR-H10]
status: draft
delivery: partial
delivery_note: "buggy: baseline gate inverted, metrics hard-coded"
acs:
  AC-1: "hkit is decoupled and locally installed (for example ~/.local/bin/hkit via install-user); a regression test runs the installed binary from a temp repo with no repo-relative paths, and cold-start usage is documented."
  AC-2: "The first baseline is hkit dogfood on this repo: verify/judge/intel evidence is stored as the baseline with a trace ID; the first real run seeds it and any later drop fails the gate."
  AC-3: "hkit emits the shared observability contract: spans/receipts honor W3C traceparent and carry trace IDs, redaction happens before any write, local OTLP JSON export is optional, and hkit works standalone without Workshop."
  AC-4: "hkit records metrics for its context (verify pass/fail and duration, gate reasons, tokens/context saved, cache hits, receipt age/staleness, defect escapes, baseline drop) and recomputes them from the source digest."
  AC-5: "Per-stack craft is encoded (Rust: Google Rust practices; Elixir: idiomatic OTP) and mise/bun guardrails apply: one mise task surface, new scripts in TypeScript with bun, no bash scripts."
---

# SPEC-H75 — hkit Dogfood, Local Install and Shared Observability (planning draft)

> **Status:** draft. Planning only; implementation starts only after owner approval.
> Tasks are sized for local qwen4 or pi + NVIDIA workers.

## 1. Context

- [INTENT-V2](../../../INTENT-V2.md) §2.1 and §4.3: observability applies to hkit too;
  dependency direction is one way (Workshop may call hkit; hkit depends on nobody);
  the shared contract is data only.
- [hkit vision](../../../vision/hkit-revamp.md): dogfood / local install first; capability
  tiers and routing profiles are separate axes; per-stack best practices.
- Existing anchors: `crates/hkit-cli` (verify, run, install/user adapters, trace spans,
  `contract`, `intel`, `judge`), `crates/hkit-core/src/otel.rs`, `metrics.rs`,
  `contract.rs`, `schemas/*.schema.json`, `packs/`. Reuse them; do not duplicate.

## 2. Scope

In scope: local install/decoupling regression; hkit dogfood baseline with drop gate;
shared observability contract emission + schema; recomputable metrics; per-stack craft
guidance and mise/bun guardrail task.

Non-goals: agent loop or process orchestration; a daemon; hosted dashboards; new Rust
workspace crates beyond the existing two; changing hkit paths (ADR-H07); implementing
Web UI (separate INTENT).

## 3. Design constraints

- Core stays Sans-IO; I/O stays in `hkit-cli`. Files `<= 750` lines; subtraction first.
- hkit imports nothing from Workshop or Agent and starts no shared process; all
  integration is CLI/JSON + versioned schemas + traceparent/OTLP.
- Redaction before persistence; Bronze read-only; `.storage/` out of git.
- Guardrails run through mise tasks; new scripts are TypeScript on bun, not bash.
- Fail closed: missing receipt, zero tests, stale tree hash or baseline drop exits
  non-zero (`hkit verify` 1, hooks 2).

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | Local-install/decoupling regression from a temp repo + docs | AC-1 | high | - |
| T02 | hkit dogfood baseline record + fail-closed drop gate on this repo | AC-2 | high | T01 |
| T03 | Shared observability contract: traceparent into spans/receipts, redaction canary, OTLP export, schema | AC-3 | high | - |
| T04 | hkit metrics collection + recompute from source digest + JSON output | AC-4 | medium | T03 |
| T05 | Per-stack craft guidance + mise/bun guardrail task and contract test | AC-5 | medium | - |

## 5. Verification

Per-task `done_when`; spec closes with `mise run lint`, `mise run test-all`,
`hkit verify --diff --ratchet --layer all --repo .`; the dogfood baseline is recorded
with a trace ID; JUDGE runs after implementation on the final tree.
