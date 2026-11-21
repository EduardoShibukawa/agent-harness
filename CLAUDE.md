# `agent-harness` (`hkit`) — Agent Map & Invariants

> Judgment, not volume. Read `ARCHITECTURE.md` and `CONVENTIONS.md` before coding.

## Repository Map
- `ARCHITECTURE.md` — Physical layout, dependency DAG, and horizon boundaries
- `VISION_AND_MVP.md` — `MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` + graduation triggers
- `CONVENTIONS.md` — 10 minimalism/anti-test-bloat rules + 12 anti-slop conventions
- `crates/hkit-core/` — 100% Sans-IO Rust core (`lib`, `hooks`, `route`, `verify`, each `<= 650L` formatted)
- `crates/hkit-cli/` — Thin synchronous Rust CLI (`main`, `hook`, `verify`, `route`, installed at `~/.local/bin/hkit`)
- `packs/` — Active Declarative Language Packs (`<= 25` lines: `rust.json`, `python.json`, `typescript.json`)
- `adapters/` — Thin host shims (`<= 50 LOC`: `claude_settings.json`, `opencode_plugin.ts`, `pi_extension.ts`)
- `schemas/` — Canonical JSON Schemas (`evidence_receipt`, `task_report`, `epic_report`, `mining_candidate`)
- `docs/adr/ADR-H01..H04` & `docs/reports/` — Architectural decisions & verified findings
- `templates/` — `worker_brief.md` (10-line Design Gate) & `validator_rubric.md`
- `data-ml/` — Medallion ETL & reporting (`medallion.py` + `reporting.py`, each `<= 750L` formatted)

## Non-Negotiable Invariants
1. **Bronze is strictly READ-ONLY:** Never modify `alti`, `opencode.db`, or `~/.claude/projects/*` (including inline interpreters).
2. **Zero secret/PII leakage:** Mandatory redaction in Silver/Gold and `HG-SECRET-ARGV`/`HG-LAYER-API-SECRET-LEAK` blocks.
3. **Design Gate first:** Declare target, ≤ N files, Non-Goals, and deepest module plan in ≤ 10 lines before editing.
4. **Subtraction-First:** Strictly 2 Rust crates (`<= 650L`/file formatted), 2 Python modules (`<= 750L`/file formatted), `CLAUDE.md <= 80` lines.
5. **Fail-Closed Verification:** Format drift, `0 tests executed`, tampered receipt, ETL manifest mismatch, or stale `blake3` tree exits `2`/`1`.
6. **Derived state lives in `.storage/`:** Never commit `.storage/` or attached host artifacts to Git.

## Verification Commands (`V3.4 Hardening`)
```bash
cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
hkit intel --diff && hkit verify --diff --ratchet --layer all && hkit hook stop
```
