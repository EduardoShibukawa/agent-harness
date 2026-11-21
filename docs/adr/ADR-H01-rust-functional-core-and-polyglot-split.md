# ADR-H01: Rust Functional Core and Polyglot Stack Split

- **Status:** Accepted (`MVP-0` contract; Rust crates deferred to `MVP-1`)
- **Context:** `hkit` combines low-latency hook/verification enforcement (`< 50ms` inner loop), DuckDB/Parquet telemetry analytics, and host adapters (`opencode`, `pi`, `claude`/AGY).
- **Decision:** Split strictly by layer strengths, activated incrementally:
  1. **Rust (`hkit-core` Sans-IO + `hkit-cli`, starting `MVP-1`):** Fast single-binary hooks, `blake3` receipts, diff verification, and model pool routing.
  2. **Python + `uv` + DuckDB (`data-ml/`, active in `MVP-0`):** Medallion ETL (`Bronze → Silver → Gold`), PII/secret redaction, citation validation, and scoring/reporting.
  3. **Thin TypeScript adapters (starting `MVP-1`):** `~30–50 LOC` host shims delegating all policy to `hkit`.
- **Consequences:** In `MVP-0`, zero Rust crates are created (`Cargo.toml` is an explicit Non-Goal) while schemas and Python Medallion validate the real corpus first.
