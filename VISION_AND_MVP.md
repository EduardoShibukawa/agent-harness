# Vision & MVP Roadmap (`MVP → V1 → V2/Vn` + earlier horizons)

> **Guiding Principle (*Judgment, not volume*):** No crate, file, abstraction, or test is added "just in case." `hkit` is the portable deterministic substrate, not a frozen harness: each repo composes its own artisanal harness (conventions/rules, skills, hooks/guardrails, checks, profiles) on top (SPEC-H59), while the safety floor stays fixed. Every vertical slice is proved on two real repos:
> 1. **Use Case #1 (Dogfooding):** `~/orca/workspaces/agent-harness/squid` itself (Python/DuckDB now; Rust + Python + TS from `MVP-1`).
> 2. **Use Case #2 (Multi-Stack Benchmark):** `alti` (`/Users/shibuka/orca/workspaces/alti/grouper` — FastAPI + DuckDB/Parquet + SQLite + React/Playwright + Jaeger), read-only for Bronze mining and dedicated-worktree smoke testing.

## Program Milestones (owner, 2026-12-16)

| Milestone | Meaning | Scope / exit criteria | Guardrails |
|---|---|---|---|
| **MVP** | Capable of dogfooding: implement using the harness/ADLC itself on this repo | First vertical slice (SPEC-H62 T0–T7), observability O1–O3, CI required checks (SPEC-H64 C1), deterministic risk floor advisory (SPEC-H65 R1), AC recipes/DoD (SPEC-H66 A1/A5), one real intent→design→JUDGE→task→worker→verify→escalation→PR→human merge on `agent-harness`; receipts, trace, human answer and merge recorded; `verified_change_rate` 100%, `trace_coverage` ≥ 95%, `span_completeness` 100%, no lost acknowledged events | No auto-merge in the Workshop pipeline (Claude-opened PRs: ADR-H13); critical/high work stays L1 in MVP; no bypass of hooks/verify; existing gates/tests pass |
| **V1** | Complete the vision discussed now | ADR-H07..H12 / SPEC-H59..H66 accepted and implemented: adaptive artisanal per-repo harness (profiles, skills, rules, hooks/guardrails), evolution loop, Elixir workshop (single `workshop` CLI and local Unix-socket daemon, [ARQ-H04](docs/architecture/ARQ-H04-workshop-interfaces-and-server.md)), ADLC boundary, code mode, dream `--once`, observability/evals, CI/CD/risk-tiered review, setup, docs role, acceptance recipes/DoD | Critical stays L1; high moves to L2 with human approval and never auto-merge; medium L2; low-risk L3 auto-merge pilot only after W2 + owner approval; L4 disabled |
| **V2** (INTENT-V2, 2026-12-21) | Separate Agent product + Workshop owner layer + hkit any-repo dogfood; autonomy with defined owner entry points; memory and OKF knowledge | [SPEC-H73](docs/apps/agent/specs/SPEC-H73-minimal-agent-product.md), [SPEC-H74](docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md), [SPEC-H75](docs/apps/hkit/specs/SPEC-H75-hkit-dogfood-and-observability.md), [SPEC-H76](docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md) (autonomy/review/diagrams), [SPEC-H77](docs/apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md) (decision ladder) and [SPEC-H78](docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md) (memory and OKF) implemented in vertical slices; pipeline INTENT→SPEC→TASKS→JUDGE→VERIFIER+BASELINE (baseline day 1); local Unix-socket server; local-first model tiers/profiles; full observability + evals; agent pulls approved INTENTs and runs everything after approval; plan/spec review with diagrams and annotations; decision ladder deterministic→classifier→JEV/Cleff→LLM; memory scopes (session/project/user) with OKF bundles and retention. Planning judged PASS 2026-12-21 | Existing gates/tests pass; fail-closed; no bypass of hooks/verify; owner sees evidence and baseline; no push without owner |
| **V3, ... Vn** | Ideas and improvements learned from using the harness + future INTENTs | Each version: written hypothesis, baseline metric, target, guardrail and experiment/A-B result; examples: expanded auto-merge classes, L4 delegated scope, model/profile promotion, new guardrail/skill, code-mode tuning, Elixir role splits, optional Tucupi integration; memory promotion and OKF knowledge packs; future INTENTs: web UI stack, code graph/retrieval, doc-grounded knowledge packs, self-improvement (autoresearch) + LoRA adapters, more baseline types | No threshold/core/CI self-edits; owner records promotion; no high-risk auto-merge; report coverage and cost |

Since 2026-12-22, PRs opened by Claude merge on their own at any milestone once reviewed
with the rubric ([ADR-H13](docs/adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md),
[`docs/intent.md`](docs/intent.md)); the auto-merge guardrails in the table apply to the
Workshop's own merge pipeline.

Milestone gates W0–W4, metric dictionary and success targets are in
[SPEC-H63](docs/apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md); CI/CD/auto-merge
rules in [SPEC-H64](docs/apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md); risk/review,
specialized agents and docs role in
[SPEC-H65](docs/apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md); AC recipes
and Definition of Done in [SPEC-H66](docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md).

## Specs & Tasks by App (`SPEC-H79`)

Hierarchy: **Vision** (required, global) → **Epic** (optional, default `misc`) → **Spec** (optional, recommended) → **Task** (required for all agent work).

| App | Specs | Tasks |
| --- | --- | --- |
| `agent` | [docs/apps/agent/specs/](docs/apps/agent/specs/) | [docs/apps/agent/tasks/](docs/apps/agent/tasks/) |
| `orchestrator` | [docs/apps/orchestrator/specs/](docs/apps/orchestrator/specs/) | [docs/apps/orchestrator/tasks/](docs/apps/orchestrator/tasks/) |
| `workshop` | [docs/apps/workshop/specs/](docs/apps/workshop/specs/) | [docs/apps/workshop/tasks/](docs/apps/workshop/tasks/) |
| `hkit` | [docs/apps/hkit/specs/](docs/apps/hkit/specs/) | [docs/apps/hkit/tasks/](docs/apps/hkit/tasks/) |
| `data-ml` | [docs/apps/data-ml/specs/](docs/apps/data-ml/specs/) | [docs/apps/data-ml/tasks/](docs/apps/data-ml/tasks/) |

## V2 — Autonomy, Plan Review and Decision Ladder (owner vision, 2026-12-21)

Owner reference: Lauren Tan, *All Code Is Slop (Except Mine)* — "do not automate a
bad loop", inverse trust pyramid, code is memory, verification as the largest token
share ([report](docs/reports/2026-12-16-lauren-tan-reference.md)). The owner's stance:
LLM is expensive but very good, so the process wraps it with deterministic checks,
clear ACs and verifiers, and uses pure LLM last.

### Autonomy and owner entry points

- **Inputs (any trigger):** agent chat, Slack, GitHub issue, schedule/cron, monitoring
  or feedback alert.
- **Owner enters only for:** INTENT alignment (discuss until both agree) and INTENT
  approval; answers to async questions (a decision inbox; no session blocks); plan/spec
  review with annotations; promotions/overrides; defined triggers (risk, ambiguity,
  failed verify, cost).
- **Automatic after INTENT approval:** the agent pulls all approved INTENTs by itself,
  drafts SPEC+TASKS, and runs the pipeline. Low-risk work proceeds within policy;
  anything needing an answer goes async; JUDGE→VERIFIER→BASELINE run automatically;
  failures loop within a fixed budget; a regression fails the gate.
- **Plan/spec review (plannotator-style):** inline comments and marks on the plan,
  spec or screen/mockup; approve/deny with structured feedback; revision diff. Specs
  carry diagrams at two levels: macro flow (INTENT) and each concrete flow, plus
  architecture and WHY/trade-offs. Exact web UI stack stays a separate open INTENT.
- **Guardrails above prose:** recurring corrections become API changes or
  deterministic checks; old examples are cleaned up (code is memory); runtime evidence
  (feature map, reusable CLI driver, screenshots/video) proves behavior; verification
  tokens are tracked.

### Decision ladder (cheapest sufficient intelligence)

Use pure LLM last; cheaper layers first, fail-closed on error or low confidence:

0. **Deterministic** policy/checks/rules/types/lint/verifier/config — when a rule is
   clear and cheap, not rigid or dumb; never false blocks.
1. **Classifier (free or local-trained)** for repeated decisions with observable
   labels: model tier (frontier/middle/local), should the owner enter the loop?, risk
   class, route/profile, task kind, stack/domain. Train on our own observability and
   outcome data; small, versioned, measured; low confidence falls through.
2. **JEV/Cleff calibrated judge** for cheap first-pass judgment (review triage, score,
   quality/risk) with confidence and escalation to System-2 when unsure. Use it a lot:
   classification is much cheaper with it.
3. **Pure LLM** for open reasoning, design, writing code and hard judgment;
   non-deterministic and highest cost; wrapped by clear ACs, guardrails, verifiers and
   baseline comparison.

### V2 slices

| Slice | Goal | Anchor |
| --- | --- | --- |
| V2-S0 | Planning baseline: INTENT-V2 + SPEC-H73..H75 + 21 tasks judged PASS | [judge report](docs/reports/2026-12-21-specs-tasks-judge.md) |
| V2-S1 | hkit any-repo dogfood + baseline gate + shared trace/metrics + craft/guardrails | SPEC-H75 T01–T05 |
| V2-S2 | Minimal Agent app + extension bus + server API + parity extensions | SPEC-H73 T01–T09 |
| V2-S3 | Workshop owner layer over Agent, pipeline, observability, evals, dogfood slice | SPEC-H74 T01–T07 |
| V2-S4 | Autonomous intake (chat/Slack/GitHub issue), async decision inbox, plan review surface, diagram specs | [SPEC-H76](docs/apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md) (draft) |
| V2-S5 | Decision ladder: deterministic → classifier → JEV/Cleff → LLM; local-first routing | [SPEC-H77](docs/apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md) (draft) |
| V2-S6 | Learned improvements/future INTENTs: web UI, code graph/retrieval, doc-grounded knowledge packs, self-improvement/LoRA, more baseline types | future INTENTS |
| V2-S7 | Memory and OKF knowledge: session/project/user memory, OKF bundles, storage port, retention and promotion | [SPEC-H78](docs/apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md) (draft) |

### Barulho Universe Rename Specs (R1–R5)

The project is renamed into the "Barulho" universe (Brazilian bar-music metaphor).
Each rename is a separate spec with full reference updates, compatibility aliases,
and REAL verification ACs. Priority order and dependencies:

| Spec | Name | Scope | Depends On | Status |
| ---- | ---- | ----- | ---------- | ------ |
| **R1** | **cavaco** | Minimal extensible Elixir agent (was `projects/agent`, `Agent.*`; now `apps/cavaco`, `Cavaco.*`) | — | Rename merged to `main` in PR #61 (`2e4a74d`); spec status still `draft` |
| **R5** | **clave** | Secrets, two phases: P1 (MVP, no R3 dep) Cavaco.Secrets resolver (env → macOS Keychain → read-only Pi/opencode auth) injected into the agent env only + hkit HG-SECRET-ARGV gate incl. `nvapi-`; P2 (post-R3) `clave` CLI/vault (age+Argon2id, init/inject/get) as barulho subcommand | R1 (agent exists); P2 after R3 | Draft (P1 P0 for dogfood) |
| **R2** | **baixo** | Elixir orchestrator/runtime: `projects/orchestrator` → `apps/baixo`, `Workshop.*` → `Baixo.*`, `mix baixo.*` | R1, R5-P1 | Draft |
| **R3** | **barulho** | Rust core/CLI: `hkit-core`/`hkit-cli` → `barulho-core`/`barulho-cli`, binary `barulho`, `hkit` alias | R2, R5-P1 | Draft (grep 2026-12-22: 805 files contain `hkit` [grep -rIl], 7819 occurrences [grep -rIo]) |
| **R4** | **afina** | Adaptive harness subcommand: `barulho afina` (bootstrap `init`/`attach` + evolution `dream`/`curate`/`evolve`) | R3, R5-P2 | Draft |

**Suggested execution order:** R1 → R5 phase 1 → R2 → R3 → R5 phase 2 → R4.
R5 phase 1 (Cavaco.Secrets + hkit secret-leak gate) is P0 for dogfood — agents need provider keys at runtime without `.env` files; R5 phase 2 (`clave` CLI/vault) lands after R3 as a barulho subcommand/app.
R2 (baixo) enables dogfood integration for R3 (barulho).
R3 (barulho) is the most invasive rename (grep: 805 files contain `hkit`; grep file count, not rename scope).
R4 (afina) consolidates fragmented commands (`hkit init`, `hkit dream*`, `hkit curate --bots`).

**Compatibility alias period:** at least one milestone (V2-S3 completion) for all renames.
- Binary aliases: `hkit` symlink → `barulho`; `mix workshop.*` wrappers → `mix baixo.*`.
- Env vars: `HKIT_*` read as aliases for `BARULHO_*` indefinitely.
- Skills: `hkit-*` names kept as aliases in `roles.json`.
- GitHub repo rename is an owner action — not planned in these specs.

### Naming: the Barulho Universe

The project adopts a Brazilian bar-music metaphor for its components:
- **barulho** (noise) = the harness toolkit repo + Rust core/CLI — makes itself heard across any repo.
- **baixo** (bass) = the Elixir orchestrator/runtime — holds the harmony and tempo, like OTP supervision.
- **cavaco** (cavaquinho) = the minimal extensible Elixir agent — the rhythm guitar, small but essential.
- **clave** (clave) = the secrets vault — the key that unlocks the rhythm, encrypts credentials, injects at runtime.
- **afina** (tunes) = the adaptive harness — bootstrap (`init`/`attach`) and evolution (`dream`, self-improvement), like tuning an instrument before and during the show.
- `data-ml` stays `data-ml` (package rename optional, low priority).

This naming replaces "hkit", "workshop", "orchestrator" across code, config, docs, skills, and installed shims.
Each rename spec (R2–R5) updates ALL references with grep-based and REAL verification ACs.
R1 (cavaco) is tracked in SPEC-H73.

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
