# ADR-H02: Harness Medallion and Evidence-Driven Self-Improvement Loop

- **Status:** Accepted
- **Context:** Raw agent logs (`opencode.db`, Claude JSONLs, git commits, governance ledgers) are noisy, contain potential secrets/PII, and cause LLM hallucination if mined directly.
- **Decision:** Enforce a strict 3-tier Medallion pipeline in `.storage/medallion/` (gitignored):
  - **Bronze (External, Read-Only):** Never mutated.
  - **Silver (`records.parquet`, `quarantine.parquet`):** Normalized UTC `Z` timestamps, mandatory secret/PII redaction across both valid and quarantined rows, exact conservation (`bronze_ingested == silver_rows + quarantine_rows`).
  - **Gold (`session_signals.parquet`, `learnings_catalog.parquet`):** Deterministic signal ranking discarding zero-pain noise before LLM Map, plus deterministic `$0` citation verification before Reduce.
- **Consequences:** All findings driving `MVP-1` are reproducible, non-leaking, and grounded in exact `ref` + `verbatim_quote` evidence.
