---
type: Spec
id: SPEC-H70
title: "Verify Hints and Compiler/Linter Error Guidance"
description: "Make hkit verify failures actionable by attaching rustc-style hints, suggested fixes and next commands, reducing token usage and agent loops."
rag_index: false
tags: [spec, verify, hints, diagnostics, v2]
related:
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-19T00:00:00Z
horizon: V2
status: active
delivery: implemented-unverified
acs:
  AC-1: "Every verify finding includes a short hint and a suggested next command."
  AC-2: "Hints are deterministic and derived from the rule id and context."
  AC-3: "Output supports --json with structured fields: rule_id, path, line, hint, suggested_command."
  AC-4: "No finding is dropped; hints never hide errors."
  AC-5: "Hints reduce repeated grep/read cycles in agent runs (measured)."
---

# SPEC-H70 — Verify Hints and Compiler Error Guidance (V2)

> **Status:** Draft. Owner idea (2026-12-19): rustc-style hints.

## 1. Problem

Verify failures often require agents to grep and re-read files to understand them.
Adding concise hints and suggested commands saves tokens and time.

## 2. Goals (V2)

1. Attach a hint and suggested command to each finding.
2. Keep output deterministic and machine-readable.
3. Never weaken fail-closed behavior.

## 3. Non-Goals (V2)

1. No auto-fix application.
2. No suppression of findings.

## 4. Design

- Extend `Finding` struct with `hint` and `suggested_command`.
- Map rule ids to hint templates.
- CLI prints rustc-style: `error[HG-...]: message` + `hint: ...` + `--> run: ...`.

## 5. Verification

1. `hkit verify --layer contract` shows hints for failures.
2. `hkit verify --json` includes hint fields.
3. Fail-closed exit codes unchanged.
"""