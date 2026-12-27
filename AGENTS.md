# `agent-harness` (`hkit`) — Agent Map & Invariants

> Judgment, not volume. Read `ARCHITECTURE.md` and `CONVENTIONS.md` before coding.

**Read first: [`docs/intent.md`](docs/intent.md)** — the owner's direction. Every routine and task reads it before acting and stops to ask when the work contradicts it.

**Work queue: [`intents/`](intents/README.md)** — INTENT, then SPEC and DRAFT aligned with the owner; only an owner-approved SPEC runs ([executor](intents/EXECUTOR.md)).

**Language and PRs ([SPEC-H80](docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md)):** everything in git and on GitHub is English (code, docs, commits, PR bodies, reviews, artifacts), whatever language the owner chats in. PR bodies follow `.github/pull_request_template.md`; evidence goes to PR artifacts (`Intent`, `Verification`, `Review`, `Fixes and decisions`) pinned to the SHA they describe; reviews follow `docs/review/RUBRIC.md`.

## Project harness
- Root config: `.harness/config.yaml`; profile is `profile:` (`frontier` | `middle` | `local`).
- Per-app config: `.harness/<app>/config.yaml`; legacy root `harness.yaml` is a fallback.
- Intent: `docs/intent.md`. Setup never writes before confirmation.
- Current state and diagrams: `docs/status/ESTADO-ATUAL.md`; docs tool research: `docs/reports/2026-12-19-docs-tools-research.md`.

## Repository Map
- `ARCHITECTURE.md` — Physical layout, dependency DAG, and horizon boundaries
- `VISION_AND_MVP.md` — `MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` + graduation triggers
- `CONVENTIONS.md` — 10 minimalism/anti-test-bloat rules + 14 anti-slop conventions
- `crates/hkit-core/` — 100% Sans-IO Rust core (`lib`, `config`, `hooks`, `hook_payload`, `shell_policy`, `allowlist`, `bronze`, `bronze_names`, `loop_guard`, `context_budget`, `intel`, `quota`, `route`, `verify`, `contract`, `atr`, `comment`, `complexity`, `correlate`, `metrics`, `mise`, `otel`, `output`, `providers`, `risk`, `doc_links`, `failing_checks`, `autoresearch`, `autoresearch_proposer`, `<= 750L` formatted)
- `crates/hkit-cli/` — Thin synchronous Rust CLI + `hkit-*` dispatcher (`main`, `config`, `hook`, `intel`, `verify`, `contract`, `layers`, `route`, `curate`, `codeintel`, `ast`, `hints`, `queries/*.scm`, `bots`, `tia`, `skills`, `mutation`, `run*`, `ptop`, `agent_shim`, `user_adapters`, `state_store`, `tool_spans`, `output`, `autoresearch`, `autoresearch_proposer`, `ratchet_base`, `~/.local/bin/hkit`); `tree-sitter` is CLI-only, core stays Sans-IO
- External dependency: `agentsview` (installed at `~/.local/bin/agentsview`) — local session telemetry and cost tracking across 80+ agents. Used via CLI+JSON for session-level token/cost attribution. SQLite archive at `~/.agentsview/`.
- `.harness/config.yaml` (legacy `harness.yaml` fallback) & `packs/` — Project portability contract + active language packs (`rust.json`, `python.json`, `typescript.json`)
- `adapters/` — Host shims: JSON hook configs (`antigravity_hooks.json`, `claude_settings.json`, `codex_hooks.json`, `<= 50` lines) and TS lifecycle glue (`opencode_plugin.ts`, `pi_extension.ts`, `agent_shim.ts`, `<= 750L`); gate policy stays in Rust
- `schemas/` — Canonical Draft 2020-12 JSON Schemas (25 files, e.g. `harness_config`, `evidence_receipt`, `verify_report`, `worker_result`, `pr_scorecard`, `telemetry_event`); list with `ls schemas/`
- `docs/INDEX.md` — Consolidated documentation entry point; `docs/apps/<app>/{specs,tasks}` per app (SPEC-H79); `docs/adr/ADR-H01..H13` & `docs/reports/` — decisions & verified findings
- Spec status — only the frontmatter `delivery` field (`draft`/`stub`/`partial`/`implemented-unverified`/`verified`); INDEX §3 and ESTADO-ATUAL §8 are generated: `mise run spec-status:write`, checked by `mise run spec-status`
- `templates/` — `worker_brief.md` (10-line Design Gate) & `validator_rubric.md`
- `roles.json` & `skills/` — Role→pool catalog + 8 skills (`orchestrate`, `reflect`, `review`, `verify`, `release`, `hook-hints` installed by `hkit install-user`; `dream_loop`, `bootstrap_dream_loop` via `hkit dream`)
- `data-ml/` — Medallion ETL, verifiers & `hkit-*` CLIs (`connectors`, `medallion`, `bronze_jail`, `reporting`, `verify_common`, `verify_etl`, `verify_ui`, `verify_cli`, `vision_judge`, `verify_api`, `dream`; E1–E4: `judge`, `judge_cascade`, `surface`, `evidence`, `worktree_probe`, `recursion`, `library`, `calibrate`; `<= 750L` formatted)
- `projects/` — Vertical-slice projects (ADR-H08, ADR-H09): `orchestrator/` (Elixir Mix app `workshop`) calls `hkit`/`hkit-redact` via CLI/JSON only
- `apps/cavaco/` — Elixir Mix app `cavaco` (agent core); orchestrator depends on it by path
- Retired: `harness/hooks/`, `harness/diagnose.py`, and the `.storage/harness/improvements/active_candidate.json` pointer; self-improvement is `--once` only (no daemon)

## Non-Negotiable Invariants
1. **Bronze is strictly READ-ONLY:** Never modify `alti`, `opencode.db`, `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*`, or `~/.pi/agent/sessions/*`, except Antigravity's own `brain/<uuid>/*.md` and `scratch/` artifacts via file tools, and Claude's `projects/<p>/memory/`.
2. **Zero secret/PII leakage:** Mandatory redaction in Silver/Gold/Quarantine and `HG-SECRET-ARGV`/`HG-LAYER-API-SECRET-LEAK` blocks.
3. **Design Gate first:** Declare target, <= N files, Non-Goals, and deepest module plan in <= 10 lines before editing.
4. **Subtraction-First:** Strictly 2 Rust crates (`<= 750L`/file formatted), Python modules `<= 750L`/file formatted, `AGENTS.md <= 80` lines (`CLAUDE.md` is the one-line `@AGENTS.md` import).
5. **Fail-Closed Verification:** Invalid `.harness/config.yaml`/`harness.yaml`, format drift, `0 tests executed`, tampered receipt, ETL mismatch, or stale `blake3` tree exits `2`/`1` (AGY JSON returns exit `0` deny/continue).
6. **Bots are owner-governed:** `~/.orca/bots/*` is READ-ONLY; `hkit curate --bots` only reports drift vs `.storage/bots_baseline.json`, and only the owner runs `--approve-bots`.
7. **Derived state lives in `.storage/`:** Never commit `.storage/` or attached host artifacts to Git (`install-user` gates global shims by `.harness/config.yaml` or legacy `harness.yaml`).
8. **No secrets or homelab infrastructure in git or CI logs (owner rule, every repo, private ones too):** no keys, tokens or passwords in code or history; no homelab IPs, hostnames or ports of real machines in files or job logs (`localhost`/`127.0.0.1` ports are fine). A leaked secret is revoked first; see `docs/intent.md`.

## Verification Commands (`Wave 8`)
```bash
mise run test-all        # cargo nextest + doctests + pytest (harness/tests) + data-ml + catalogs + adapters (bun)
mise run ci-gate         # eval pipeline + PASS/FAIL gate (mise run eval-pipeline)
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && mise run test
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
mise run judge                # E1 opt-in deterministic PR scorecard (+ opt-in JEV/System-2 cascade)
uv run --project data-ml hkit-harness2 --repo . --dry-run   # E3 Prove->Compose optimizer (opt-in)
hkit doctor --repo . && hkit intel --diff --jit --repo . && hkit verify --diff --ratchet --layer all && hkit hook stop   # opt-in: --tier3 mutation
```

Note: the alti product snapshot (`src/`, `common/`, product `tests/`) is retired (SPEC-H21); `tests/fixtures/{hooks,tui}` are hkit test fixtures.
