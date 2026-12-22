---
type: Spec
id: SPEC-R1
title: "Rename Agent app to Cavaco (fixes clash with Elixir's built-in Agent)"
description: "Rename the standalone Elixir agent app from `workshop_agent` (module prefix `Agent`) to `cavaco` (module prefix `Cavaco`), move from `projects/agent/` to `apps/cavaco/`, update all references, and remove `ignore_module_conflict: true`."
rag_index: false
tags: [spec, agent, rename, cavaco, elixir, module-conflict]
related:
  - docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
updated: 2026-12-21T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09]
status: active
acs:
  AC-1: "`git mv projects/agent apps/cavaco` completes; app name is `:cavaco` in mix.exs; module prefix is `Cavaco` (e.g., `Cavaco.Server`, `Cavaco.Loop`, `Cavaco.Provider`, `Cavaco.Auth`, `Cavaco.CLI`, `Cavaco.Tools`, `Cavaco.Memory`, `Mix.Tasks.Cavaco.Serve`); `mix cavaco.serve` works; default socket/state dir is `~/.cavaco/`."
  AC-2: "`ignore_module_conflict: true` removed from mix.exs; Elixir's stdlib `Agent` module is no longer shadowed."
  AC-3: "Orchestrator dep updated to `{:cavaco, path: \"../../apps/cavaco\"}`; all `Agent.` references meaning OUR agent changed to `Cavaco.`; Elixir stdlib `Agent` usage (if any) preserved."
  AC-4: "All references updated: `mise.toml` (`agent:*` -> `cavaco:*`), `.harness/projects/agent/` -> `.harness/apps/cavaco/`, docs texts referring to `projects/agent`/`Agent.*`/`workshop_agent` updated, `ARCHITECTURE.md`, `AGENTS.md` (<= 80 lines), `README.md`, `docs/INDEX.md` (SPEC-R1 row), `VISION_AND_MVP.md`, `docs/vision/*.md`, `crates/hkit-core/src/risk.rs` (if it names `projects/agent`)."
  AC-5: "`grep -rIn \"projects/agent\\|workshop_agent\\|Agent\\.\\(Loop\\|Server\\|Provider\\|Auth\\|CLI\\|Tools\\|Memory\\)\" --exclude-dir={target,_build,deps,.git,.storage}` returns nothing (except historical reports in `docs/reports/`)."
  AC-6: "`cd apps/cavaco && mix deps.get && mix compile --warnings-as-errors && mix test` passes; same for `projects/orchestrator`; `mix cavaco.serve --socket /tmp/cavaco-test.sock` starts server; `mix workshop.demo` runs stub mode and prints JSON report; `mise run test-all` passes."

---

# SPEC-R1 — Rename Agent to Cavaco (V2)

> **Status:** Active. Renames the standalone agent app to avoid module conflict with Elixir's stdlib `Agent`.

## 1. Problem

The agent app (`projects/agent`, app `:workshop_agent`, modules `Agent.*`) shadows Elixir's built-in `Agent` module (stdlib `GenServer` wrapper). This requires `ignore_module_conflict: true` in mix.exs, which hides real conflicts. The owner decided on **Cavaco** (Barulho universe: barulho=repo, baixo=orchestrator, cavaco=agent, clave=secrets, afina=harness bootstrap).

## 2. Scope

In scope:
- Move `projects/agent` -> `apps/cavaco` (git mv)
- App name: `:workshop_agent` -> `:cavaco`
- Module prefix: `Agent` -> `Cavaco` (all `Agent.*` modules)
- Mix task: `Mix.Tasks.Agent.Serve` -> `Mix.Tasks.Cavaco.Serve` (`mix agent.serve` -> `mix cavaco.serve`)
- Default socket/state dir: `~/.agent/` -> `~/.cavaco/`
- Remove `ignore_module_conflict: true`
- Orchestrator: dep path + all internal `Agent.` refs -> `Cavaco.`
- All config/docs references updated (see AC-4)
- Env vars unchanged (`OPENAI_API_KEY`, `OPENAI_API_BASE`)

Non-goals:
- No behavior changes to the agent runtime
- No changes to `docs/apps/agent/` folder name (stays for now)
- No changes to historical reports in `docs/reports/`

## 3. Mapping Table

| Old | New |
| --- | --- |
| `projects/agent/` | `apps/cavaco/` |
| `:workshop_agent` | `:cavaco` |
| `Agent.Application` | `Cavaco.Application` |
| `Agent.Server` | `Cavaco.Server` |
| `Agent.Loop` | `Cavaco.Loop` |
| `Agent.Provider` | `Cavaco.Provider` |
| `Agent.Auth` | `Cavaco.Auth` |
| `Agent.CLI` | `Cavaco.CLI` |
| `Agent.Tools` | `Cavaco.Tools` |
| `Agent.Memory` | `Cavaco.Memory` |
| `Agent.Config` | `Cavaco.Config` |
| `Agent.Protocol` | `Cavaco.Protocol` |
| `Agent.Redaction` | `Cavaco.Redaction` |
| `Agent.Extensions` | `Cavaco.Extensions` |
| `Agent.Checkpoint` | `Cavaco.Checkpoint` |
| `Agent.Session` | `Cavaco.Session` |
| `Agent.Catalog` | `Cavaco.Catalog` |
| `Agent.MCP` | `Cavaco.MCP` |
| `Agent.Packages` | `Cavaco.Packages` |
| `Agent.Permissions` | `Cavaco.Permissions` |
| `Agent.Observability` | `Cavaco.Observability` |
| `Agent.Mods` | `Cavaco.Mods` |
| `Agent.ScriptRunner` | `Cavaco.ScriptRunner` |
| `Agent.Trust` | `Cavaco.Trust` |
| `Agent.Trace` | `Cavaco.Trace` |
| `Agent.Context.*` | `Cavaco.Context.*` |
| `Mix.Tasks.Agent.Serve` | `Mix.Tasks.Cavaco.Serve` |
| `mix agent.serve` | `mix cavaco.serve` |
| `~/.agent/` | `~/.cavaco/` |
| `.harness/projects/agent/` | `.harness/apps/cavaco/` |
| `agent:deps` etc. | `cavaco:deps` etc. |

## 4. Verification

See AC-1 through AC-6 above. Each AC is a hard gate; the spec closes only when all pass.
