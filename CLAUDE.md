# `agent-harness` (`hkit`) — Agent Map & Invariants

> Judgment, not volume. Read `ARCHITECTURE.md` and `CONVENTIONS.md` before coding.

## Repository Map
- `ARCHITECTURE.md` — Physical layout, dependency DAG, and horizon boundaries
- `VISION_AND_MVP.md` — `MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` + graduation triggers
- `CONVENTIONS.md` — 10 minimalism/anti-test-bloat rules + 12 anti-slop conventions
- `docs/adr/ADR-H01..H04` — Expensive-to-reverse architectural decisions
- `docs/reports/` — Verified findings reports (e.g., `alti-mining-findings.md`)
- `schemas/` — Canonical JSON Schemas (`task_report`, `epic_report`, `mining_candidate`)
- `templates/` — `worker_brief.md` (10-line Design Gate) & `validator_rubric.md`
- `data-ml/` — Medallion ETL (`Bronze → Silver → Gold`), citation validator, scoring

## Non-Negotiable Invariants
1. **Bronze is strictly READ-ONLY:** Never modify `alti`, `opencode.db`, or `~/.claude/projects/*`.
2. **Zero secret/PII leakage:** Mandatory redaction before writing Silver, Gold, or `quarantine`.
3. **Design Gate first:** Every worker declares target, ≤ N files, Non-Goals, and deepest module plan in ≤ 10 lines before editing.
4. **Subtraction-First:** No single-caller wrappers, no test bloat, no unrequested `.md` files outside `docs/`.
5. **Fail-Closed Verification:** `0 tests executed` or stale/missing evidence is always `FAIL`/`exit 2`.
6. **Derived state lives in `.storage/`:** Never commit `.storage/` artifacts to Git.

## Verification Commands (`MVP-0`)
```bash
cd data-ml && uv run ruff check . && uv run pytest -q
```
