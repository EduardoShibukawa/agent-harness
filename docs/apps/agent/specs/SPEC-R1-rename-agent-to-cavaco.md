---
type: Spec
id: SPEC-R1
title: "Rename Agent app to Cavaco (fixes clash with Elixir's built-in Agent)"
description: "Renames the standalone Elixir agent app from `projects/agent/` (Mix app `:workshop_agent`, old `Agent` module prefix) to `apps/cavaco/` (Mix app `:cavaco`, `Cavaco` prefix). Removes `ignore_module_conflict`, updates the orchestrator dep, moves the socket dir to `~/.cavaco/`, provides `mix cavaco.serve`, and updates all references."
rag_index: false
tags: [spec, agent, rename, cavaco, elixir]
related:
  - docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md
  - docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09]
status: draft
delivery: implemented-unverified
delivery_note: "rename merged in PR #61"
acs:
  AC-1: "App lives in `apps/cavaco/`, Mix app is `:cavaco`, module prefix is `Cavaco` (`Cavaco.Application`, `Cavaco.Server`, `Cavaco.Loop`, `Cavaco.Provider`, `Cavaco.Auth`, `Cavaco.CLI`, `Cavaco.Tools`, `Cavaco.Memory`, `Mix.Tasks.Cavaco.Serve`); `mix cavaco.serve` starts a server with default socket `~/.cavaco/cavaco.sock`."
  AC-2: "`ignore_module_conflict` is removed; no module clashes with Elixir's built-in `Agent`; `mix compile --warnings-as-errors` passes."
  AC-3: "Orchestrator dep is `{:cavaco, path: \"../../apps/cavaco\"}`; references to our agent use `Cavaco.*` while genuine stdlib `Agent` usage stays; `mix workshop.demo --fixture <repo>` prints JSON in stub mode."
  AC-4: "References updated in `mise.toml` (`cavaco:*` tasks), `.harness/apps/cavaco/`, docs, `ARCHITECTURE.md`, `AGENTS.md` (<= 80 lines), `README.md`, `docs/INDEX.md` (SPEC-R1 row), `VISION_AND_MVP.md`, `docs/vision/*.md`. Historical `docs/reports/` stay untouched."
  AC-5: "Legacy app-path, app-name and old module-prefix references are gone from active code/docs; only unrelated `projects/agent-harness` medallion paths, Workshop's own modules and historical reports remain."
  AC-6: "Both apps run `mix deps.get`, `mix compile --warnings-as-errors` and `mix test`; the server smoke test creates its socket; `mise run test-all` passes."
---

# SPEC-R1 — Rename Agent app to Cavaco (V2)

## Why

SPEC-H73 created the agent app under `projects/agent/` as `:workshop_agent` with an old
`Agent` module prefix. Its server module shadowed Elixir's built-in `Agent` server and
`ignore_module_conflict: true` hid the clash. Owner decision (Barulho universe): the
agent is **Cavaco** (barulho=repo, baixo=orchestrator, cavaco=agent, clave=secrets,
afina=harness bootstrap). This spec renames the app and removes the conflict; no
functional change to the agent logic.

## Mapping

| Old | New |
| --- | --- |
| `projects/agent/` | `apps/cavaco/` |
| Mix app `:workshop_agent` | Mix app `:cavaco` |
| module prefix `Agent` | module prefix `Cavaco` |
| `Mix.Tasks.Agent.Serve`, `mix agent.serve` | `Mix.Tasks.Cavaco.Serve`, `mix cavaco.serve` |
| socket dir `~/.agent/`, `agent.sock` | `~/.cavaco/`, `cavaco.sock` |
| `.harness/projects/agent/`, `mise agent:*` | `.harness/apps/cavaco/`, `mise cavaco:*` |
| orchestrator dep path `../agent` | `../../apps/cavaco` |

Env vars (`OPENAI_API_KEY`, `OPENAI_API_BASE`) are unchanged. The docs folder
`docs/apps/agent/` keeps its name for now.

## Verification

```bash
cd apps/cavaco && mix deps.get && mix compile --warnings-as-errors && mix test
cd projects/orchestrator && mix deps.get && mix compile --warnings-as-errors && mix test
cd apps/cavaco && (mix cavaco.serve --socket /tmp/cavaco-test.sock &) ; sleep 5; ls -la /tmp/cavaco-test.sock
cd projects/orchestrator && mix workshop.demo --fixture <git-init'd repo with pyproject.toml>
mise run test-all
```
