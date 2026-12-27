# Repo Split by Context

## Decision

The monorepo splits into 3 independent repos, grouped by bounded context.
Each repo has its own CI. They communicate via hkit CLI/JSON (the protocol).

## Repos

### Repo 1: chapeleira (Rust + TS adapters)

- hkit CLI + core (Sans-IO Rust)
- adapters (TS lifecycle glue: opencode, pi, agent_shim)
- schemas, packs, config
- Language: Rust (core), TypeScript (adapters)
- Role: deterministic layer (verification, guardrails, hints, docs)
- Apps (Pixies): `capi` (guardrails), `viny` (hints), `caimana` (verify), `índio` (docs)

### Repo 2: escarlate (Elixir)

- `hugo` app (agent core, ex-cavaco)
- `grio` app (orchestrator / control plane, ex-workshop)
- Language: Elixir
- Role: agent runtime and orchestration

### Repo 3: tempo (Python)

- ETL, verifiers, medallion (ex-data-ml)
- Package: `tempo_data` (ex-hkit_data)
- Language: Python
- Role: data pipeline and verification tools
- Apps: `mefisto` (ETL/medallion), `saci` (verifiers), `palavras` (data core)

## Communication

```
┌──────────┐     CLI/JSON     ┌──────────┐
│escarlate │ ◄──────────────► │chapeleira│
│ (Elixir) │                  │  (Rust)  │
└──────────┘                  └──────────┘
     │                              │
     │                              │
     ▼                              ▼
┌──────────┐                  ┌──────────┐
│  tempo   │ ◄─── hkit ──────│  schemas │
│ (Python) │                  │  packs   │
└──────────┘                  └──────────┘
```

- hkit is the protocol (CLI/JSON). All repos consume it.
- No in-process plugins. CLI/JSON only (ADR-H08, ADR-H09).
- Each repo is independent: own CI, own tests, own release.

## Name mapping (old → new)

| Old (monorepo) | New (split repo) | Repo |
|---|---|---|
| `crates/hkit-core`, `crates/hkit-cli` | unchanged (technical names) | chapeleira |
| `adapters/` | unchanged | chapeleira |
| `apps/cavaco` | `apps/hugo` | escarlate |
| `projects/orchestrator` (`workshop`) | `projects/grio` | escarlate |
| `data-ml` | repo root | tempo |
| `hkit_data` (Python package) | `tempo_data` | tempo |

## Status

- Monorepo: agent-harness (current, still holds ported copies; cleanup pending)
- Split: executed. Repos: Xbuka/chapeleira, Xbuka/escarlate, Xbuka/tempo.
- Names: final (see docs/vision/naming-lore.md).
