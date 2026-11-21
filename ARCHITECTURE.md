# Architecture — `~/orca/agent-harness` (`hkit`)

## 1. Purpose & Design Thesis
`agent-harness` (`hkit`) is a cross-provider engineering harness built on three principles:
1. **Contract-First:** Canonical JSON Schemas are the single source of truth across Rust, Python, and TypeScript.
2. **Functional Core, Imperative Shell (Sans-IO):** Deterministic policy, scoring, routing, ratchet, layer checks, and code-intel live in pure functions; I/O, CLI invocation, and DuckDB/Parquet stores live at thin boundaries.
3. **Evidence-Driven Evolution:** Features enter only after real pain is measured in our own dogfooding (`agent-harness`) and benchmark corpus (`alti`).

## 2. Current Physical Map (`Wave 4 — Portability + Live Quota + AGY/Pi Medallion`)

```text
~/orca/agent-harness/
├── CLAUDE.md                 # Minimal entry map & hard invariants (<= 80 lines)
├── ARCHITECTURE.md           # This physical layout & dependency DAG
├── VISION_AND_MVP.md         # Horizon roadmap (MVP-0 -> Visão Ideal)
├── CONVENTIONS.md            # Minimalism, anti-test-bloat, and anti-slop rules
├── harness.yaml              # Canonical dogfooding portability contract (`schemas/harness_config.schema.json`)
├── Cargo.toml                # Rust workspace (strictly 2 crates)
├── crates/
│   ├── hkit-core/src/        # 100% Sans-IO pure decision core (<= 650L per file formatted)
│   │   ├── lib.rs            # Shared types, VisionJudge/DiscoveredModel, DEFAULT_PROTECTED_PATHS, core tests
│   │   ├── config.rs         # Pure YAML-subset/JSON parser + fail-closed `HarnessConfig` validator
│   │   ├── hooks.rs          # PreToolUse boundary-aware guards (Bronze RO, inline interpreters), Stop gate, 3x breaker
│   │   ├── quota.rs          # Live Orca `rateLimits` snapshot parser, bucket resolution, `--exclude-family`, `vision_judge`
│   │   ├── route.rs          # Pool routing, frontier classification, escalate_only Laya, curation hotspots
│   │   └── verify.rs         # Output cap, budget-aware anti-slop ratchet, ETL/UI-API layers, symbols, LanguagePack validator
│   └── hkit-cli/src/         # Thin synchronous Rust CLI shell (`~/.local/bin/hkit`, <= 650L per file formatted)
│       ├── main.rs           # Clap dispatch, intel, doctor/route/verify/hook CLI wiring
│       ├── config.rs         # `harness.yaml` loader, `attach`/`detach`, `hkit doctor` diagnostics
│       ├── hook.rs           # Pre/Post/Stop runners (`harness.yaml` protected_paths injection), blake3 tree hash, tamper check
│       ├── verify.rs         # `harness.yaml` overrides + active packs loader, fmt/ruff/pytest/tsc execution, ETL check, ratchet
│       └── route.rs          # Gold Parquet loaders, `orca account list --json` cache (120s TTL), `pi`/`opencode` discovery, route
├── packs/                    # Declarative Language Packs (<= 25 lines: `rust.json`, `python.json`, `typescript.json`)
├── adapters/                 # Thin host shims (<= 50 LOC each; installed via `hkit attach`)
│   ├── claude_settings.json
│   ├── opencode_plugin.ts
│   └── pi_extension.ts
├── docs/
│   ├── adr/                  # ADR-H01..H04 (only high-reversal-cost decisions)
│   └── reports/              # Verified findings (`alti-mining`, `v2-self-improvement`, `v3-visao-ideal`, `wave4-portability-quota`)
├── schemas/                  # Draft 2020-12 JSON Schemas (additionalProperties: false)
│   ├── harness_config.schema.json
│   ├── evidence_receipt.schema.json
│   ├── mining_candidate.schema.json
│   ├── task_report.schema.json
│   └── epic_report.schema.json
├── templates/                # Worker brief (10-line Design Gate) & Validator rubric
├── data-ml/                  # Python + uv + DuckDB Medallion & deterministic verifiers
│   ├── pyproject.toml
│   ├── src/hkit_data/        # Deep Python modules (<= 750L each formatted)
│   │   ├── connectors.py     # Bronze RO connectors (OpenCode, Claude, Antigravity, Pi, `hkit` receipts/hook_state)
│   │   ├── medallion.py      # Redaction, schemas, Bronze RO -> Silver -> Gold + manifest.json orchestration
│   │   └── reporting.py      # Citation validation, shard export, Laya calibration, EpicReport scoring, CLI
│   └── tests/
│       └── test_medallion.py # High-risk invariant tests (<= 750L formatted)
└── .storage/                 # Gitignored derived artifacts (receipts, slop-baseline, hook_state, quota_cache, manifest.json, Parquet, reports)
```

## 3. Dependency DAG (`Wave 4`)

```mermaid
flowchart TD
    Bronze["External Bronze (READ-ONLY): alti, opencode.db, ~/.claude, ~/.gemini, ~/.pi, .storage"] --> DataML["data-ml/ (connectors + medallion + reporting)"]
    Schemas["schemas/*.schema.json"] --> DataML
    Schemas --> Core["crates/hkit-core (Sans-IO Rust)"]
    HarnessYAML["harness.yaml + packs/*.json"] --> CLI["crates/hkit-cli (`hkit` on PATH)"]
    Core --> CLI
    Orca["orca account list --json"] --> CLI
    Adapters["adapters/ (claude, opencode, pi <= 50 LOC)"] --> CLI
    CLI --> Storage[".storage/receipts/, quota_cache, hook_state, reports"]
    DataML --> Gold["Gold Parquet + manifest.json + laya_weights.json"]
    Gold --> CLI
```

## 4. Boundary Rules
- **External Bronze Immutability:** `data-ml/` opens SQLite with `?mode=ro` and reads `~/.claude`, `~/.gemini`, `~/.pi`, and `.storage` strictly read-only; `hkit-core` denies mutating Bronze paths and inline-interpreter commands (`exit 2`); smoke tests run only on disposable detached worktrees outside `alti/grouper`.
- **Sans-IO Purity:** `crates/hkit-core` forbids `unsafe`, `.unwrap()`, `.expect()`, `panic!`, and performs zero filesystem, network, or subprocess I/O.
- **Zero Crate Bloat & Mandatory Formatting:** Strictly 2 Rust crates (`hkit-core`, `hkit-cli`, each `.rs <= 650L` formatted under `cargo fmt`) and cohesive Python modules (`<= 750L` formatted under `ruff format`).
- **Storage Isolation:** Attached host configs, `slop-baseline.json`, `hook_state.json`, `quota_cache.json`, `latest.json` receipts, `manifest.json`, Parquet datasets, and machine-generated `.storage/reports/` remain untracked in `.storage/`.
