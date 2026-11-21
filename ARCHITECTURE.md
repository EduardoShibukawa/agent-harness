# Architecture — `~/orca/agent-harness` (`hkit`)

## 1. Purpose & Design Thesis
`agent-harness` (`hkit`) is a cross-provider engineering harness built on three principles:
1. **Contract-First:** Canonical JSON Schemas are the single source of truth across Rust, Python, and TypeScript.
2. **Functional Core, Imperative Shell (Sans-IO):** Deterministic policy, scoring, routing, ratchet, layer checks, and code-intel live in pure functions; I/O, CLI invocation, and DuckDB/Parquet stores live at thin boundaries.
3. **Evidence-Driven Evolution:** Features enter only after real pain is measured in our own dogfooding (`agent-harness`) and benchmark corpus (`alti`).

## 2. Current Physical Map (`MVP-1+ / V1 / V2 / V3.4 Hardening`)

```text
~/orca/agent-harness/
├── CLAUDE.md                 # Minimal entry map & hard invariants (<= 80 lines)
├── ARCHITECTURE.md           # This physical layout & dependency DAG
├── VISION_AND_MVP.md         # Horizon roadmap (MVP-0 -> Visão Ideal)
├── CONVENTIONS.md            # Minimalism, anti-test-bloat, and anti-slop rules
├── Cargo.toml                # Rust workspace (strictly 2 crates)
├── crates/
│   ├── hkit-core/src/        # 100% Sans-IO pure decision core (<= 650L per file formatted)
│   │   ├── lib.rs            # Shared types & public re-exports
│   │   ├── hooks.rs          # PreToolUse guards (inline-interpreter Bronze RO), Stop gate, canonical receipt hash, 3x breaker
│   │   ├── route.rs          # Pool routing, frontier classification, escalate_only Laya, curation hotspots
│   │   └── verify.rs         # Output cap, anti-slop ratchet, ETL/UI-API layers, symbols, LanguagePack validator
│   └── hkit-cli/src/         # Thin synchronous Rust CLI shell (`~/.local/bin/hkit`, <= 650L per file formatted)
│       ├── main.rs           # Clap dispatch, intel, attach/detach, canonical_repo & shared helpers
│       ├── hook.rs           # Pre/Post/Stop runners, untracked-aware blake3 working_tree_hash, receipt tamper check
│       ├── verify.rs         # Active packs loader, fmt/ruff/pytest/tsc execution, real manifest ETL check, ratchet
│       └── route.rs          # Gold Parquet loaders (canonical --repo), model discovery cache (v2), route & curate
├── packs/                    # Declarative Language Packs (<= 25 lines: `rust.json`, `python.json`, `typescript.json`)
├── adapters/                 # Thin host shims (<= 50 LOC each; installed via `hkit attach`)
│   ├── claude_settings.json
│   ├── opencode_plugin.ts
│   └── pi_extension.ts
├── docs/
│   ├── adr/                  # ADR-H01..H04 (only high-reversal-cost decisions)
│   └── reports/              # Verified findings (`alti-mining`, `v2-self-improvement`, `v3-visao-ideal`)
├── schemas/                  # Draft 2020-12 JSON Schemas (additionalProperties: false)
│   ├── evidence_receipt.schema.json
│   ├── mining_candidate.schema.json
│   ├── task_report.schema.json
│   └── epic_report.schema.json
├── templates/                # Worker brief (10-line Design Gate) & Validator rubric
├── data-ml/                  # Python + uv + DuckDB Medallion & deterministic verifiers
│   ├── pyproject.toml
│   ├── src/hkit_data/        # Strictly 2 deep modules (<= 750L each formatted)
│   │   ├── medallion.py      # Bronze RO -> Silver -> Gold + manifest.json + CLI entrypoint
│   │   └── reporting.py      # Citation validation, shard export, Laya calibration, EpicReport scoring
│   └── tests/
│       └── test_medallion.py # Strictly high-risk invariant tests
└── .storage/                 # Gitignored derived artifacts (receipts, slop-baseline, hook_state, manifest.json, Parquet, laya_weights.json, reports)
```

## 3. Dependency DAG (`MVP-1+ / V1 / V2 / V3.4 Hardening`)

```mermaid
flowchart TD
    Bronze["External Bronze (READ-ONLY): alti repo, opencode.db, ~/.claude/projects"] --> DataML["data-ml/ (medallion.py + reporting.py)"]
    Schemas["schemas/*.schema.json"] --> DataML
    Schemas --> Core["crates/hkit-core (Sans-IO Rust)"]
    Packs["packs/{rust,python,typescript}.json"] --> CLI["crates/hkit-cli (`hkit` on PATH)"]
    Core --> CLI
    Adapters["adapters/ (claude, opencode, pi <= 50 LOC)"] --> CLI
    CLI --> Storage[".storage/receipts/, slop-baseline.json, hook_state.json"]
    DataML --> Gold["Gold Parquet + manifest.json + laya_weights.json (`escalate_only`, 1,924 sessions)"]
    Gold --> CLI
```

## 4. Boundary Rules
- **External Bronze Immutability:** `data-ml/` opens SQLite with `?mode=ro`, `hkit-core` denies mutating Bronze paths, git mutations, and inline-interpreter commands (`exit 2`), and smoke tests run only on disposable detached worktrees outside `alti/grouper`.
- **Sans-IO Purity:** `crates/hkit-core` forbids `unsafe`, `.unwrap()`, `.expect()`, `panic!`, and performs zero filesystem, network, or subprocess I/O.
- **Zero Crate Bloat & Mandatory Formatting:** Strictly 2 Rust crates (`hkit-core`, `hkit-cli`, each `.rs <= 650L` formatted under `cargo fmt`) and 2 Python deep modules (`medallion.py`, `reporting.py`, each `<= 750L` formatted under `ruff format`).
- **Storage Isolation:** Attached host configs, `slop-baseline.json`, `hook_state.json`, `latest.json` receipts, `manifest.json`, Parquet datasets, and machine-generated `.storage/reports/` remain untracked in `.storage/`.
