# Architecture — `~/orca/agent-harness` (`hkit`)

## 1. Purpose & Design Thesis
`agent-harness` (`hkit`) is a cross-provider engineering harness built on three principles:
1. **Contract-First:** Canonical JSON Schemas are the single source of truth across Rust, Python, and TypeScript.
2. **Functional Core, Imperative Shell (Sans-IO):** Deterministic policy, scoring, routing, and citation checks live in pure functions; I/O, CLI invocation, and external stores live at thin boundaries.
3. **Evidence-Driven Evolution:** Features enter only after real pain is measured in our own dogfooding (`agent-harness`) and benchmark corpus (`alti`).

## 2. Current Physical Map (`MVP-0`)

```text
~/orca/agent-harness/
├── CLAUDE.md                 # Minimal entry map & hard invariants (<= 80 lines)
├── ARCHITECTURE.md           # This physical layout & dependency DAG
├── VISION_AND_MVP.md         # Horizon roadmap (MVP-0 -> Visão Ideal)
├── CONVENTIONS.md            # Minimalism, anti-test-bloat, and anti-slop rules
├── docs/
│   ├── adr/                  # ADR-H01..H04 (only high-reversal-cost decisions)
│   └── reports/              # Verified findings reports (e.g., alti-mining-findings.md)
├── schemas/                  # Draft 2020-12 JSON Schemas (additionalProperties: false)
│   ├── mining_candidate.schema.json
│   ├── task_report.schema.json
│   └── epic_report.schema.json
├── templates/                # Worker brief (10-line Design Gate) & Validator rubric
├── data-ml/                  # Python + uv + DuckDB Medallion & deterministic verifiers
│   ├── pyproject.toml
│   ├── src/hkit_data/
│   │   └── medallion.py      # Deep module: Bronze RO -> Silver -> Gold -> Validator -> Reports
│   └── tests/
│       └── test_medallion.py # Strictly high-risk invariant tests
└── .storage/                 # Gitignored derived artifacts (Parquet, batches, reports)
```

## 3. Target Dependency DAG (`MVP-0` -> `MVP-1+`)

```mermaid
flowchart TD
    Bronze["External Bronze (READ-ONLY): alti repo, opencode.db, ~/.claude/projects"] --> DataML["data-ml/ (Python + DuckDB)"]
    Schemas["schemas/*.schema.json"] --> DataML
    DataML --> Storage[".storage/medallion/ (Silver + Quarantine + Gold Parquet)"]
    DataML --> Reports[".storage/reports/ & docs/reports/"]

    subgraph Future_MVP1["Future MVP-1+ (Explicitly Out of MVP-0)"]
        Core["crates/hkit-core (Sans-IO Rust)"] --> CLI["crates/hkit-cli"]
        CLI --> Adapters["Thin Host Adapters (.claude, .opencode, .pi)"]
    end
    Schemas -.-> Core
```

## 4. Boundary Rules
- **External Bronze Immutability:** `data-ml/` opens SQLite with `?mode=ro`, invokes `git log` read-only, and never writes into `/Users/shibuka/orca/workspaces/alti/grouper`, `/Users/shibuka/Projetos/alti`, `~/.local/share/opencode/`, or `~/.claude/`.
- **Storage Isolation:** All Parquet datasets, worker mining shards/candidates, and machine-generated `.storage/reports/` remain untracked in `.storage/`.
- **No Premature Splitting:** In `MVP-0`, `data-ml/src/hkit_data/medallion.py` is intentionally kept as one cohesive deep module until a second genuine consumer or compilation boundary justifies splitting (*Rule of Three*).
