---
type: Spec
id: SPEC-H78
title: "Memory and Open Knowledge (OKF) for Agent and Workshop"
description: "Adds a memory and knowledge system for Agent and Workshop in the OKF style: markdown bundles with YAML frontmatter, three scopes (session, project, user), a storage port (file by default, optional DB), retention and promotion through the self-improvement pipeline, compact preservation of required memory, and Obsidian compatibility."
rag_index: false
tags: [spec, memory, okf, knowledge, agent, workshop, elixir, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/workshop-revamp.md
  - docs/vision/open-items.md
  - docs/specs/SPEC-H73-minimal-agent-product.md
  - docs/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
updated: 2026-12-21T00:00:00Z
horizon: V2
status: draft
delivery: stub
acs:
  AC-1: "Agent and Workshop store and read memory as OKF bundles (markdown + YAML frontmatter) across three scopes (session, project, user) through a storage port with a file backend by default; memory is portable, human-readable and Obsidian-compatible."
  AC-2: "Session memory is captured while the agent works and is preserved through compact; it can be cleared after analysis; required memory is never dropped by compact."
  AC-3: "Project and user memory have configurable roots (repo-local and user-global, optionally a separate managed repo) and follow scope precedence; user memory is shared across repos."
  AC-4: "A self-improvement pipeline analyzes finished sessions (judge -> score -> good/bad -> action items) and promotes useful learnings to project/user memory; low-value session memory is archived and pruned by a retention policy."
  AC-5: "OKF export/import and retention policy keep disk bounded; memory carries trace IDs and provenance; secrets and PII are redacted before any write."
---

# SPEC-H78 — Memory and Open Knowledge (OKF) for Agent and Workshop (planning draft)

> **Status:** draft. Planning only; implementation starts only after the owner approves.
> Tasks are sized for local qwen4 or pi + NVIDIA workers.

## 1. Context

- [INTENT-V2](../../../INTENT-V2.md) §9 (future intents) and [open-items](../../../vision/open-items.md)
  item 11 (memory, OKF, session/project/user scopes, retention, self-improvement).
- [SPEC-H62](../../workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md) already names memory scopes;
  this spec makes them concrete and portable. Note: SPEC-H62's scopes (intent, epic,
  task, run, decision, learning) are event-log entity scopes; SPEC-H78's scopes
  (session, project, user) are storage/lifetime scopes.
- [SPEC-H73](SPEC-H73-minimal-agent-product.md) context loaders (T06), compact hook
  (T04, extension/mods bus), memory extension (T07) and redaction/observability (T08)
  provide the hooks.
- OKF: vendor-neutral markdown + YAML frontmatter bundles, cross-linked, readable by
  humans and agents, no runtime required. Reference:
  https://github.com/open-knowledge-format/open-knowledge-format
- Owner stance: simplicity first; file by default, optional DB later; artifacts must
  be readable without depending on code; Obsidian compatible.

## 2. Scope

In scope: memory model and scopes; OKF bundle format; storage port with file backend
(default) and optional DB; session memory lifecycle and compact preservation;
project/user memory roots and config; self-improvement promotion pipeline
(analyze -> judge -> score -> good/bad -> action items -> promote/prune); OKF
export/import; retention policy; redaction and trace IDs.

Non-goals: implementing a database backend now (port only); web UI for memory;
auto-merge or core self-edits; replacing existing event log/SQLite stores;
implementing LoRA training (tracked separately).

## 3. Design constraints

- Vertical slices under `apps/cavaco/lib/agent/memory/` and
  `projects/orchestrator/lib/workshop/memory/`; tests mirrored; files `<= 750` lines;
  `@spec` on public functions.
- Pure decision logic (promotion, retention, compact selection) separate from I/O;
  secrets/PII redacted before any write; evidence in `.storage/` only.
- Compact must never drop required memory (session contract, task contract, decision
  log, project/user memory). Optional history is discarded first.
- Storage is a port: file backend default; DB backend optional and swappable.
- OKF bundles are markdown + YAML frontmatter with   `type`, `title`, `description`, `resource`,
  `tags`, `timestamp`, `scope`, `trace_id`, `status`, `generated`.
- Fail closed on malformed bundle or missing scope.

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | Memory model, OKF bundle format and storage port with file backend | AC-1 | medium | - |
| T02 | Session memory lifecycle and compact preservation | AC-2 | high | T01, H73 T04, H73 T06 |
| T03 | Project/user memory roots, config and scope precedence | AC-3 | medium | T01 |
| T04 | Self-improvement pipeline: analyze -> judge -> score -> promote/prune | AC-4 | high | T02, T03 |
| T05 | OKF export/import, Obsidian compatibility and retention policy | AC-5 | medium | T01 |

## 5. Verification

Per-task `done_when` (`mise run cavaco:check` / `mise run workshop:check`); spec closes
with `mise run workshop:check`, `mise run cavaco:check`, and
`hkit verify --diff --ratchet --layer all --repo .`; JUDGE runs after implementation
on the final tree. The first real run uses this repo's own SPEC/TASKS and records
evidence under `.storage/`.
