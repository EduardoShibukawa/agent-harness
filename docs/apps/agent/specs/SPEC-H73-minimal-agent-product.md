---
type: Spec
id: SPEC-H73
title: "Minimal Agent Product — Separate Elixir Core, Extension Bus, Agent-First API and Parity Extensions"
description: "Extracts the Elixir agent into its own open-closed Mix app (projects/agent): model loop, providers, sessions, tools, config/trust, permissions, extension/mods bus, Unix-socket API, tracing hooks and parity extensions (AGENTS.md, rules, skills, subagents, commands, packages, MCP, memory, checkpoints)."
rag_index: false
tags: [spec, agent, elixir, extensions, mods, skills, subagents, mcp, server, v2]
related:
  - docs/INTENT-V2.md
  - docs/vision/agent-feature-matrix.md
  - docs/vision/workshop-revamp.md
  - docs/vision/open-items.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H68-agent-runtime-and-adlc-compat.md
updated: 2026-12-21T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09]
status: draft
acs:
  AC-1: "projects/agent is a standalone Mix app (workshop_agent) with zero dependency on hkit or Workshop, owning the model loop, OpenAI-compatible provider API, sessions, tool registry, config scope hierarchy with trust, and permission modes; mise run agent:check passes."
  AC-2: "The extension/mods bus is open-closed: handlers can observe, rewrite or answer tool.call, prompt.submit, model.request, session.start, compact and ui.render with deterministic order; permission guards run above mods; trust is explicit per scope; errors are caught, logged and surfaced."
  AC-3: "Agent-first Unix-socket API (JSON lines first): submit, status, inbox/cursor, stream, answer and cancel, with a thin CLI client, bare/non-interactive mode, machine-readable events and exit codes, and owner-only socket permissions."
  AC-4: "Parity features ship as built-in default extensions: AGENTS.md/rules hierarchy, skills (SKILL.md + scripts/references/assets; declared runner and permissions; TS via bun in a sandbox child process), subagents, commands, packages/catalog manifest validation, MCP client, memory and checkpoints."
  AC-5: "Observability hooks: every model call, tool call, extension event and session transition emits events/spans with trace IDs and redaction before persistence; local OTLP JSON export is optional; the Agent depends on neither hkit nor Workshop."
  AC-6: "Rust NIF policy: Port/external Rust binary is the default; a NIF needs a profiled bottleneck, ships a pure-Elixir fallback, catches/logs/surfaces errors, uses dirty schedulers for long work, and its crate respects the two-Rust-crates invariant (root workspace unchanged unless the owner approves)."
  AC-7: "Workshop consumes projects/agent by path through its public API only; legacy mix tasks become thin clients; existing Workshop tests stay green."
---

# SPEC-H73 — Minimal Agent Product (V2)

> **Status:** draft (planning only; tasks ready for local qwen4 or pi + NVIDIA workers;
> do not implement until the owner approves).

## 1. Context

- [INTENT-V2](../INTENT-V2.md) §4: Agent is a separate product/app; Workshop is the
  owner's layer built as extensions over it; dependency direction is one way.
- [agent feature matrix](../vision/agent-feature-matrix.md): parity features as
  extensions, no bloated core.
- The current runtime lives in `projects/orchestrator/lib/workshop/agent.ex` and
  `agent/tools.ex` (hardcoded prompt, 8 tool names, `:tool_defs` hook). It must become
  the reusable app `projects/agent/` with the core minimal and every parity feature an
  extension.
- All work here is done by LLM agents with dogfood; every practice must prove itself
  through dogfood and measurement.

## 2. Scope

In scope: standalone Mix app; core modules; extension/mods bus; agent-first Unix socket
API and thin CLI; built-in parity extensions; observability hooks; NIF policy;
Workshop path-dependency migration.

Non-goals (this spec): Workshop pipeline/server changes (SPEC-H74); hkit changes
(SPEC-H75); web UI stack (separate open INTENT); marketplace hosting; a NIF in this
phase (Port first); moving `hkit` paths.

## 3. Design constraints

- Vertical slices under `projects/agent/lib/agent/<slice>/`, tests mirrored under
  `test/agent/<slice>/`; public functions have `@spec`; decisions are pure functions,
  I/O at slice edges.
- App name `workshop_agent`, module prefix `Agent` (confirm in T01). Each file `<= 750`
  lines; split at the cap, never squeeze.
- No `Code.eval_*` of model input in the main BEAM; `.exs` extension code loads only
  from trusted scopes or runs in a sandbox process.
- Core is open-closed: nobody edits core to add a capability; use extension points.
- Errors are caught, logged with trace ID, surfaced to clients and fall back to pure
  Elixir when a NIF fails.
- Observed shared contract: W3C traceparent, local OTLP JSON, versioned JSON schemas,
  redaction before persistence; Agent knows neither hkit nor Workshop.
- Monorepo tooling: mise pins tools and owns tasks; TypeScript scripts run with bun, not
  bash. Add `.harness/projects/agent/config.yaml` and `mise run agent:check`.

## 4. Tasks

| Task | Deliverable | ACs | Risk | Depends |
| --- | --- | --- | --- | --- |
| T01 | `projects/agent` Mix app scaffold, mise/agent config, boot test | AC-1 | high | - |
| T02 | Config scope + trust + permission modes + sessions | AC-1 | medium | T01 |
| T03 | Model loop, provider API, tool registry, span callback boundary | AC-1, AC-5 | high | T02 |
| T04 | Extension/mods bus (observe/rewrite/answer) | AC-2 | high | T01, T02 |
| T05 | Unix socket protocol, thin CLI, bare mode | AC-3 | high | T03, T04 |
| T06 | AGENTS.md/rules/skills/subagents/commands loaders + script runner | AC-4 | medium | T02, T04 |
| T07 | Packages/catalog, MCP client, memory, checkpoints | AC-4 | medium | T06 |
| T08 | Shared observability hooks, redaction, OTLP export, NIF fallback guard | AC-5, AC-6 | medium | T03 |
| T09 | Workshop path dependency on the Agent app; legacy tasks thin; tests green | AC-7 | high | T05, T08 |

## 5. Verification

Each task uses its own `done_when`; the spec closes with `mise run agent:check`,
`mise run workshop:check`, `cargo fmt --all -- --check && cargo clippy --workspace
--all-targets -- -D warnings && cargo test -q`, and `hkit verify --diff --ratchet --layer all
--repo .`. JUDGE runs after implementation; evidence is bound to the final tree hash.
