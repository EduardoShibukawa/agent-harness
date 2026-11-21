# `agent-harness` (`hkit`) — Agent Map & Invariants

> Judgment, not volume. Read `ARCHITECTURE.md` and `CONVENTIONS.md` before coding.

## Repository Map
- `ARCHITECTURE.md` — Physical layout, dependency DAG, and horizon boundaries
- `VISION_AND_MVP.md` — `MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` + graduation triggers
- `CONVENTIONS.md` — 10 minimalism/anti-test-bloat rules + 12 anti-slop conventions
- `crates/hkit-core/` — 100% Sans-IO Rust core (`hooks`, `stop`, `route`, `laya`, `packs`, `ratchet`, `layers`, `intel`, `curate`)
- `crates/hkit-cli/` — Thin synchronous Rust CLI (`hkit hook|verify|intel|route|curate|attach|detach`)
- `packs/` — Declarative Language Packs (`<= 25` lines: `rust.json`, `python.json`, `typescript.json`)
- `adapters/` — Thin host shims (`<= 50 LOC`: `claude_settings.json`, `opencode_plugin.ts`, `pi_extension.ts`)
- `schemas/` — Canonical JSON Schemas (`evidence_receipt`, `task_report`, `epic_report`, `mining_candidate`)
- `docs/adr/ADR-H01..H04` & `docs/reports/` — Architectural decisions & verified findings
- `templates/` — `worker_brief.md` (10-line Design Gate) & `validator_rubric.md`
- `data-ml/` — Medallion ETL (`Bronze → Silver → Gold`, `laya-calibrate` weights), scoring

## Non-Negotiable Invariants
1. **Bronze is strictly READ-ONLY:** Never modify `alti`, `opencode.db`, or `~/.claude/projects/*`.
2. **Zero secret/PII leakage:** Mandatory redaction in Silver/Gold and `HG-SECRET-ARGV`/`HG-LAYER-API-SECRET-LEAK` blocks.
3. **Design Gate first:** Declare target, ≤ N files, Non-Goals, and deepest module plan in ≤ 10 lines before editing.
4. **Subtraction-First:** Strictly 2 Rust crates, no single-caller wrappers, no test bloat, `CLAUDE.md <= 80` lines.
5. **Fail-Closed Verification:** `0 tests executed`, ratchet regression, ETL conservation/leak break, or missing/stale `blake3` receipt exits `2`/`1`.
6. **Derived state lives in `.storage/`:** Never commit `.storage/` or attached host artifacts to Git.

## Verification Commands (`MVP-1+ / V1 Unified / V2`)
```bash
cargo clippy --all-targets -- -D warnings && cargo test
cd data-ml && uv run ruff check . && uv run pytest -q
./target/release/hkit intel --diff && ./target/release/hkit verify --diff --ratchet --layer all && ./target/release/hkit hook stop
```
