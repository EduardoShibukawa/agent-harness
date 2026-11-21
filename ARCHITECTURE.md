# Architecture — `~/orca/agent-harness` (`hkit`)

## 1. Purpose & Design Thesis
`agent-harness` (`hkit`) is a cross-provider engineering harness built on three principles:
1. **Contract-First:** Canonical JSON Schemas are the single source of truth across Rust, Python, and TypeScript.
2. **Functional Core, Imperative Shell (Sans-IO):** Deterministic policy, scoring, routing, ratchet, layer checks, and code-intel live in pure functions; I/O, CLI invocation, and DuckDB/Parquet stores live at thin boundaries.
3. **Evidence-Driven Evolution:** Features enter only after real pain is measured in our own dogfooding (`agent-harness`) and benchmark corpus (`alti`).

## 2. Current Physical Map (`MVP-1+ / V1 Unified / V2`)

```text
~/orca/agent-harness/
├── CLAUDE.md                 # Minimal entry map & hard invariants (<= 80 lines)
├── ARCHITECTURE.md           # This physical layout & dependency DAG
├── VISION_AND_MVP.md         # Horizon roadmap (MVP-0 -> Visão Ideal)
├── CONVENTIONS.md            # Minimalism, anti-test-bloat, and anti-slop rules
├── Cargo.toml                # Rust workspace (strictly 2 crates)
├── crates/
│   ├── hkit-core/            # 100% Sans-IO pure decision core (hooks, stop, route, escalate, curate, ratchet, layers, intel)
│   └── hkit-cli/             # Thin synchronous Rust CLI shell (`hkit hook|verify|intel|route|curate|attach|detach`)
├── adapters/                 # Thin host adapters (<= 50 LOC each; installed via `hkit attach`)
│   ├── claude_settings.json
│   ├── opencode_plugin.ts
│   └── pi_extension.ts
├── docs/
│   ├── adr/                  # ADR-H01..H04 (only high-reversal-cost decisions)
│   └── reports/              # Verified findings reports (alti-mining-findings.md, v2-self-improvement-findings.md)
├── schemas/                  # Draft 2020-12 JSON Schemas (additionalProperties: false)
│   ├── evidence_receipt.schema.json
│   ├── mining_candidate.schema.json
│   ├── task_report.schema.json
│   └── epic_report.schema.json
├── templates/                # Worker brief (10-line Design Gate) & Validator rubric
├── data-ml/                  # Python + uv + DuckDB Medallion & deterministic verifiers
│   ├── pyproject.toml
│   ├── src/hkit_data/
│   │   └── medallion.py      # Deep module: Bronze RO -> Silver -> Gold (session_signals, module_health, routing_outcomes, co_change_pairs) -> Reports
│   └── tests/
│       └── test_medallion.py # Strictly high-risk invariant tests
└── .storage/                 # Gitignored derived artifacts (receipts, slop-baseline, hook_state, Parquet, reports)
```

## 3. Dependency DAG (`MVP-1+ / V1 Unified / V2`)

```mermaid
flowchart TD
    Bronze["External Bronze (READ-ONLY): alti repo, opencode.db, ~/.claude/projects"] --> DataML["data-ml/ (Python + DuckDB)"]
    Schemas["schemas/*.schema.json"] --> DataML
    Schemas --> Core["crates/hkit-core (Sans-IO Rust)"]
    Core --> CLI["crates/hkit-cli (`hkit` < 50ms)"]
    Adapters["adapters/ (claude, opencode, pi <= 50 LOC)"] --> CLI
    CLI --> Storage[".storage/receipts/, slop-baseline.json, hook_state.json"]
    DataML --> Gold["Gold Parquet (session_signals, learnings_catalog, module_health, routing_outcomes, co_change_pairs)"]
    Gold --> CLI
```

## 4. Boundary Rules
- **External Bronze Immutability:** `data-ml/` opens SQLite with `?mode=ro`, `hkit-core` denies mutating Bronze paths/commands (`exit 2`), and smoke tests run only on disposable detached worktrees outside `alti/grouper`.
- **Sans-IO Purity:** `crates/hkit-core` forbids `unsafe`, `.unwrap()`, `.expect()`, `panic!`, and performs zero filesystem, network, or subprocess I/O.
- **Zero Crate Bloat:** Strictly 2 Rust crates (`hkit-core`, `hkit-cli`) and 1 Python deep module (`medallion.py`).
- **Storage Isolation:** Attached host configs, `slop-baseline.json`, `hook_state.json`, `latest.json` receipts, Parquet datasets, and machine-generated `.storage/reports/` remain untracked in `.storage/`.
