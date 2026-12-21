# Vision & MVP Roadmap (`MVP → V1 → V2/Vn` + earlier horizons)

> **Guiding Principle (*Judgment, not volume*):** No crate, file, abstraction, or test is added "just in case." `hkit` is the portable deterministic substrate, not a frozen harness: each repo composes its own artisanal harness (conventions/rules, skills, hooks/guardrails, checks, profiles) on top (SPEC-H59), while the safety floor stays fixed. Every vertical slice is proved on two real repos:
> 1. **Use Case #1 (Dogfooding):** `~/orca/workspaces/agent-harness/squid` itself (Python/DuckDB now; Rust + Python + TS from `MVP-1`).
> 2. **Use Case #2 (Multi-Stack Benchmark):** `alti` (`/Users/shibuka/orca/workspaces/alti/grouper` — FastAPI + DuckDB/Parquet + SQLite + React/Playwright + Jaeger), read-only for Bronze mining and dedicated-worktree smoke testing.

## Program Milestones (owner, 2026-12-16)

| Milestone | Meaning | Scope / exit criteria | Guardrails |
|---|---|---|---|
| **MVP** | Capable of dogfooding: implement using the harness/ADLC itself on this repo | First vertical slice (SPEC-H62 T0–T7), observability O1–O3, CI required checks (SPEC-H64 C1), deterministic risk floor advisory (SPEC-H65 R1), AC recipes/DoD (SPEC-H66 A1/A5), one real intent→design→JUDGE→task→worker→verify→escalation→PR→human merge on `agent-harness`; receipts, trace, human answer and merge recorded; `verified_change_rate` 100%, `trace_coverage` ≥ 95%, `span_completeness` 100%, no lost acknowledged events | No auto-merge; critical/high work stays L1 in MVP; no bypass of hooks/verify; existing gates/tests pass |
| **V1** | Complete the vision discussed now | ADR-H07..H12 / SPEC-H59..H66 accepted and implemented: adaptive artisanal per-repo harness (profiles, skills, rules, hooks/guardrails), evolution loop, Elixir workshop (single `workshop` CLI and local Unix-socket daemon, [ARQ-H04](docs/architecture/ARQ-H04-workshop-interfaces-and-server.md)), ADLC boundary, code mode, dream `--once`, observability/evals, CI/CD/risk-tiered review, setup, docs role, acceptance recipes/DoD | Critical stays L1; high moves to L2 with human approval and never auto-merge; medium L2; low-risk L3 auto-merge pilot only after W2 + owner approval; L4 disabled |
| **V2, V3, ... Vn** | Ideas and improvements learned from using the harness | Each version: written hypothesis, baseline metric, target, guardrail and experiment/A-B result; examples: expanded auto-merge classes, L4 delegated scope, model/profile promotion, new guardrail/skill, code-mode tuning, Elixir role splits, optional Tucupi integration | No threshold/core/CI self-edits; owner records promotion; no high-risk auto-merge; report coverage and cost |

Milestone gates W0–W4, metric dictionary and success targets are in
[SPEC-H63](docs/specs/SPEC-H63-observability-traces-and-metrics.md); CI/CD/auto-merge
rules in [SPEC-H64](docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md); risk/review,
specialized agents and docs role in
[SPEC-H65](docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md); AC recipes
and Definition of Done in [SPEC-H66](docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md).

## V1 operational learnings (2026-12-18)

- Agent integration is not uniform: pi needs `--api-key` (auth.json is stale), codex needs
  `--skip-git-repo-check`; both need timeouts. Add a standard agent adapter (env, timeout,
  module naming) to the eval kit and broker.
- The eval runner must print progress and bound agent/suite time; otherwise runs look hung.
- Hidden suites must halt on success (`System.halt(0)`), not only on failure.
- Keep eval baseline optional; V1 core does not depend on it.
- Specs stay `draft` until owner approval; learnings are recorded here, not as status flips.

## V1 interface note (2026-12-20)

- Development keeps `mix workshop.*`. V1 adds the user interface in [ARQ-H04](docs/architecture/ARQ-H04-workshop-interfaces-and-server.md): first a single `workshop` CLI (no Mix at runtime, JSON, fail-closed exit codes), then an owner-run local daemon on a Unix domain socket (`0600`) with owner and dispatch tokens. No network port, no auto-merge, no bypass of hooks, verify or receipts.

## Earlier hkit Horizon Detail (folded into the program milestones)

The table below is the earlier `hkit`/Harness² roadmap. Its criteria remain as detailed
acceptance evidence, folded into `MVP`, `V1` and `V2/Vn` above (mapping in SPEC-H63 §5.3).
The old "zero auto-merge to main" note applies to curator/deslop bot PRs; workshop
low-risk auto-merge is governed by SPEC-H64.

| Horizon | What Exists for Real | Explicit Non-Goals | Objective Graduation Trigger |
| :--- | :--- | :--- | :--- |
| **MVP-0** *(Evidence First)* | `~/orca/workspaces/agent-harness/squid` contracts/docs + minimal `data-ml/` Medallion (`Bronze RO → Silver redacted → Gold session_signals`) + `alti` Map/Reduce mining with deterministic citation verification + 1st `EpicReport`. | Zero Rust crates (`Cargo.toml`, `hkit-core`, `hkit-cli`); zero LSP daemon; zero TS adapters; zero Playwright UI L0–L3; zero `curator-bot`, `Laya`, or `ReleaseReport`. | Idempotent 2× Medallion, 0 canary secret leaks, 100% cited `alti` findings, ranked Top 3–5 pains (`user_harness` vs `alti_only`) + `MVP-0` `EpicReport` PASS. |
| **MVP-1** *(Minimal Dogfooded Core)* | Only 2 Rust crates (`hkit-core` Sans-IO + `hkit-cli` thin binary) + 3 thin TS host adapters (`~30–50 LOC` each): `hkit route`, `hkit verify --diff` + `hkit hook` (`blake3` receipt, circuit breaker 3×), `hkit attach/detach`. | No splitting into 8 crates; no LSP daemon; no UI L0–L3; no `mutmut`/`Stryker`; no `Laya`. | `hkit` dogfooded on `>= 3` real PRs in `agent-harness` + smoke-attached to an `alti` test worktree; hook `< 50ms`, zero false-positive blocks. |
| **V1** *(1 Slice per Proven Pain)* | Slices prioritized strictly by `MVP-0` findings & dogfooding friction: **V1-A** Warm LSP + `code-intel`; **V1-B** Layer verifiers (`verify_etl.py`, API/OTel, UI L0–L3); **V1-C** Anti-slop ratchet (`slop-baseline.json`). | No slice enters without proven pain from `MVP-0`/`MVP-1`. | `>= 30` real Gold sessions across both repos with cost & verification telemetry. |
| **V2** *(Self-Improvement Loop)* | Gold `module_health.parquet` (**Token Tax:** `tokens_per_change`, `files_read/edited`, `churn × defects`, `co_change_pairs`) + 1 personal `curator-bot` + `deslop` Draft PRs with before/after proof. | No auto-merge for curator/deslop bot PRs; bot never edits product repos unapproved; workshop auto-merge follows SPEC-H64. | `>= 2` measured improvement cycles + `>= 200` labeled `routing_outcomes`. |
| **Visão Ideal** *(Delivered)* | Local **Laya** (`escalate_only`, `laya_weights.json`) calibrated on `1,920` real `routing_outcomes`, `hkit route --laya-escalate`, 3 validated Language Packs (`packs/{rust,python,typescript}.json`), and 2nd de-slop ratchet (`medallion.py` `1,358->786L`, `lib.rs` `1,640->786L`, `main.rs` `1,464->779L`, `max_file_lines=786`). | Never train ML without real outcomes; never ship unused packs. | Sustained reduction in `tokens_per_change` and defect escape rate (`docs/reports/v3-visao-ideal-findings.md`). |
| **E5** *(Project-Evolving Skills)* | `hkit` remains the immutable portable execution floor (`hooks`, `verify`, `blake3` receipts, `packs/`, `intel`); each project calibrates its own `.hkit/skills/<slug>/SKILL.md` offline via `E4` (`Draft PR` only) and serves them statelessly via 2-meta-tool Progressive MCP (`hkit-mcp`, `SPEC-H36`) alongside `egd_judicious` Lite (`SPEC-H35`). | Never generate skills with an LLM at runtime; never load unreviewed `.storage/` instructions; never move `verify`/hooks into MCP or break `hkit-core` 750L cap. | Paired A/B across `opencode` + `pi`: turn-1 overhead `<= 400` tok, `active_tokens <= baseline`, `>= 90%` skill recall, `p95 < 50ms`, and `>= 5%` defect-escape drop without rework regression (`ADR-H06`). |
