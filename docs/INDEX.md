---
type: Index
id: HKF-ROOT
title: agent-harness (hkit) — Documentation Index
description: Map of architecture, vision, decisions, specifications, and verification reports in agent-harness, following the OKF layout with H-series identifiers.
rag_index: false
tags: [index, docs, hkit, harness, harness2, jev]
related:
  - README.md
  - ARCHITECTURE.md
  - CONVENTIONS.md
  - VISION_AND_MVP.md
updated: 2026-12-22T00:00:00Z
---

# Documentation Index — `agent-harness` (`hkit`)

Start with [AGENTS.md](../AGENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md), and [CONVENTIONS.md](../CONVENTIONS.md) for active invariants and module boundaries.

Task-scope fields — `touch`, `tests_frozen` and `done_when` — have one authoritative home: the frontmatter of [templates/worker_brief.md](../templates/worker_brief.md); [spec_contract.schema.json](../schemas/spec_contract.schema.json) only validates its shape. [SPEC-H66](apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md) defines one bounded verification recipe and one executed-test receipt per artifact type (§3.3, §5).

## 1. Vision & Architecture

- [intents/](../intents/README.md): fila de trabalho do repo — INTENT, SPEC e DRAFT alinhados com o owner, aprovação da SPEC sempre humana e o [executor](../intents/EXECUTOR.md) que roda cada SPEC aprovada.
- [INTENT-V2](INTENT-V2.md): aligned planning intent — factory goal, pipeline (INTENT/SPEC/TASKS/JUDGE/VERIFIER + BASELINE gate), observability and evals, monorepo with hkit, Agent and Workshop, model capability tiers/profiles, autonomy/owner entry points + plan review/diagrams, decision ladder (deterministic→classifier→JEV/Cleff→LLM) and open questions.
- [Vision: hkit revamp](vision/hkit-revamp.md), [Vision: Workshop revamp](vision/workshop-revamp.md), [Subagents reference](vision/subagents-reference.md), [Agent feature matrix](vision/agent-feature-matrix.md), [Open items](vision/open-items.md): revamp vision, factory/pipeline role, validation, subagent notes, parity matrix vs Claude Code, Antigravity, pi, opencode, a0lite and Codex, and options for the open alignment items.
- [Flow & state audit (2026-12-21)](reports/2026-12-21-flow-audit.md): current state of every app, usage, docs coverage, scores and gaps to the factory vision.

- [Estado atual (2026-12-20)](status/ESTADO-ATUAL.md): o que já existe, diagramas Mermaid (arquitetura, ciclo ADLC, config do monorepo e portão de verificação), como usar orquestrador/agente/ADLC, status das specs e pendências para a visão final.
- [Referência do Workshop](../docs/reference/workshop/README.md): um doc por módulo com funções públicas, uso e detalhes de implementação.
- [README do orquestrador](../projects/orchestrator/README.md): comandos `mix workshop.*`, API do orquestrador, agente e ADLC.
- [VISION_AND_MVP.md](../VISION_AND_MVP.md): Program milestones (`MVP` dogfood-ready → `V1` complete vision → `V2/Vn` learned improvements) plus the earlier `hkit` horizon detail (`MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` / Wave 8).
- [ARQ-H01 — Adaptive & Judged Harness Vision (Post-Wave 8)](architecture/ARQ-H01-adaptive-harness-vision.md): Next-horizon architecture combining `hkit` deterministic execution guards (Degrau 0), opt-in `mise` / CI PR Scorecard + JEV/System-2 Judge Cascade (Degrau 1), and offline `Harness²`-style recursive calibration + Experience Library (Degrau 2), configured in `.hkit/`.
- [ARQ-H02 — Foreign-Toolchain Repos: Intent (rev. 3)](architecture/ARQ-H02-project-archetype-intent.md): Intent only (no decision). Claims `hkit` assumes one repo = one of three toolchains; five measurable properties a fourth toolchain must satisfy through the existing `verify` path. Revision 3 accepts both 2026-12-06 `FAIL` verdicts and cuts the archetype taxonomy, project identity, per-project storage, the parallel `bootstrap` and revision 2's doctor/detection extras. Mechanism in [SPEC-H44](apps/hkit/specs/SPEC-H44-project-bootstrap-and-project-scope.md).
- [ARQ-H03 — Adaptive Harness and Multi-Project Intent](architecture/ARQ-H03-adaptive-harness-intent.md): Adaptive per-project harness (setup interview, profiles `frontier`/`middle`/`local`, evolution loop, deferred LoRA) and the harness/orchestrator/ADLC split, with the external references and AI Engineer talks used as sources.
- [ARQ-H04 — Workshop Interfaces and Local Server](architecture/ARQ-H04-workshop-interfaces-and-server.md): how owner, agents and CI use the Workshop today (`mix workshop.*`) and the proposed path: single `workshop` CLI, then a local Unix-socket daemon; keeps the fail-closed, local-only and no-auto-merge rules.
- Stack best practices: [README](best-practices/README.md) — short source-based rules for [Rust](best-practices/rust.md), [Python](best-practices/python.md), [TypeScript](best-practices/typescript.md) and [Elixir](best-practices/elixir.md); vertical slices everywhere (ADR-H09); guidance for planning/setup, gates stay in packs and `verify`.
- Review rubric: [RUBRIC](review/RUBRIC.md) — version 3 (English): daily audit (Part A), PR review (Part B) and SPEC review (Part C), with the reference for each criterion; per-PR records in `docs/review/`.

## 2. Decisions (`docs/adr/`)

- [ADR-H01 — Rust Functional Core and Polyglot Stack Split](adr/ADR-H01-rust-functional-core-and-polyglot-split.md)
- [ADR-H02 — Harness Medallion and Self-Improvement Loop](adr/ADR-H02-harness-medallion-and-self-improvement-loop.md)
- [ADR-H03 — Dynamic Model Pools, Laya, and Mandatory Structs](adr/ADR-H03-dynamic-model-pools-laya-and-mandatory-structs.md)
- [ADR-H04 — Verification UX, Receipts, and Anti-Slop Ratchet](adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md)
- [ADR-H05 — OS-Level Bronze Jail for hkit's Own Readers](adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md)
- [ADR-H06 — Stateless Progressive MCP for Project-Evolving Skills (Amends ADR-H04 #1)](adr/ADR-H06-progressive-project-skills-mcp.md)
- [ADR-H07 — Multi-Project Repo Layout and Adaptive Harness Boundary](adr/ADR-H07-multi-project-and-adaptive-harness.md) (Accepted; keeps hkit paths, creates `projects/orchestrator/` for the Elixir workshop once specs/tasks are defined — see round 2 report)
- [ADR-H08 — Elixir Workshop Runtime, Durable State and Code-Mode Tooling](adr/ADR-H08-elixir-workshop-runtime.md) (Accepted; Elixir orchestrator directly, Rust harness via CLI/JSON, SQLite event log, escalation and code-mode capability API)
- [ADR-H09 — Vertical Slice Architecture for All Code](adr/ADR-H09-vertical-slice-architecture.md) (Accepted; vertical slices everywhere, deviations only for a performance requirement with a written reason)
- [ADR-H10 — Observability, Traces and Success Metrics](adr/ADR-H10-observability-traces-and-metrics.md) (Proposed; local-first OTel/OTLP traces, SQLite event log as source of truth, versioned metric dictionary, milestone targets)
- [ADR-H11 — CI/CD, Auto-Merge, Risk-Tiered Review and Post-Merge Learning](adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md) (Proposed; GitHub PR/merge-queue enforcement, mise/bun CI, risk classes with JEV first-pass review, gated low-risk auto-merge, post-merge learning, agent-run setup) — decision 3 partly superseded by ADR-H13
- [ADR-H12 — Intent-First Design Gate and Judge Before Implementation Tasks](adr/ADR-H12-intent-first-design-gate-and-judge.md) (Proposed; intent contract before design, design agent produces design/FR/NFR/stack/milestones/tasks, JUDGE PASS before task materialization)
- [ADR-H13 — Claude-Opened PRs Merge After the Rubric Review](adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md) (Accepted 2026-12-22; owner decision: Claude-opened PRs merge at any risk class after the rubric review; supersedes ADR-H11 decision 3 for those PRs)

## 3. Active & Next-Horizon Specifications (`docs/apps/<app>/specs/`)

Status has one source: the `delivery` field in each spec's frontmatter, with the owner's definition of done from the [truthful spec audit 2026-12-22](reports/2026-12-22-truthful-spec-audit.md): `draft` / `stub` / `partial` / `implemented-unverified` / `verified` (a real run with a receipt). `status: draft|active` is only the contract-gate switch. The table below is generated; change a spec's status in its frontmatter and run `mise run spec-status:write`.

<!-- spec-status:begin (generated by `mise run spec-status:write` from the spec frontmatter; edit the spec, not this block) -->
| ID | App | Specification | Horizon | Delivery |
|---|---|---|---|---|
| **SPEC-H01** | data-ml | [PR Scorecard & Judge Cascade (Degrau 1 — Mise / CI)](apps/data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md) | - | `implemented-unverified` |
| **SPEC-H02** | data-ml | [Versioned Candidate Surface & Evidence Workspace (Harness² Sandbox)](apps/data-ml/specs/SPEC-H02-editable-surface-and-evidence.md) | - | `implemented-unverified` |
| **SPEC-H03** | data-ml | [Offline Recursive Harness Optimization (Propose -> Probe -> Compose)](apps/data-ml/specs/SPEC-H03-recursive-propose-probe-compose.md) | - | `implemented-unverified` |
| **SPEC-H04** | data-ml | [Experience Library & Periodic Calibration Job (Harnessing-Level Recursion)](apps/data-ml/specs/SPEC-H04-experience-library-and-periodic-calibration.md) | - | `implemented-unverified` |
| **SPEC-H05** | hkit | [Multi-Agent Parity, Sharded Locked State & Rust Tool Spans](apps/hkit/specs/SPEC-H05-multi-agent-parity-and-state-hardening.md) | - | `draft` |
| **SPEC-H06** | hkit | [SDLC Doc Chain, Task Contracts & Anti-Slop Gates](apps/hkit/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md) | V1 | `implemented-unverified` |
| **SPEC-H07** | hkit | [Product-Repo Portability for Contracts, RED Markers and the Slop Ratchet](apps/hkit/specs/SPEC-H07-product-repo-portability-for-contracts.md) | V1 | `implemented-unverified` |
| **SPEC-H08** | hkit | [Hooks Gate Deliverables, Not Thinking](apps/hkit/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md) | V1 | `implemented-unverified` |
| **SPEC-H09** | hkit | [Bronze Reads by Shell and Staged Verify-then-Commit](apps/hkit/specs/SPEC-H09-bronze-reads-and-staged-commits.md) | V1 | `implemented-unverified` |
| **SPEC-H10** | hkit | [Closed Bronze Shell Check](apps/hkit/specs/SPEC-H10-closed-bronze-shell-check.md) | V1 | `implemented-unverified` |
| **SPEC-H11** | hkit | [Fewer Bronze False Denials and Root Format Drift](apps/hkit/specs/SPEC-H11-bronze-false-denials.md) | V1 | `implemented-unverified` |
| **SPEC-H12** | data-ml | [OS-Level Bronze Jail for the Medallion ETL](apps/data-ml/specs/SPEC-H12-bronze-jail-for-medallion.md) | V1 | `implemented-unverified` |
| **SPEC-H13** | data-ml | [UI Layer Passes the Design Spec to the Visual Judge](apps/data-ml/specs/SPEC-H13-ui-layer-design-spec.md) | V1 | `implemented-unverified` |
| **SPEC-H14** | hkit | [Context-Budget Advisory on PostToolUse](apps/hkit/specs/SPEC-H14-context-budget-advisory.md) | V1 | `implemented-unverified` |
| **SPEC-H15** | hkit | [Clean Test Telemetry, Kept Worker Events, Commit-Proof Receipts](apps/hkit/specs/SPEC-H15-dogfood-telemetry-and-commit-flow.md) | V1 | `implemented-unverified` |
| **SPEC-H16** | hkit | [Context-Budget Advisory for OpenCode, Antigravity and the Owner](apps/hkit/specs/SPEC-H16-context-budget-on-all-hosts.md) | V1 | `implemented-unverified` |
| **SPEC-H17** | hkit | [Antigravity PostToolUse Contract and Harness Hygiene](apps/hkit/specs/SPEC-H17-agy-post-contract-and-harness-hygiene.md) | V1 | `implemented-unverified` |
| **SPEC-H18** | hkit | [alti Dogfood Findings (Bronze Read-Only Git and Project Slop Budget)](apps/hkit/specs/SPEC-H18-alti-dogfood-findings.md) | V1 | `implemented-unverified` |
| **SPEC-H19** | data-ml | [Laya Cold Start Stays Free and Context Budget per Model Window](apps/data-ml/specs/SPEC-H19-laya-cold-start-and-model-context-windows.md) | V1 | `implemented-unverified` |
| **SPEC-H20** | data-ml | [Curate Project Scope and File Hotspots (post-H19 alti Dogfood)](apps/data-ml/specs/SPEC-H20-curate-project-scope-and-file-hotspots.md) | V2 | `implemented-unverified` |
| **SPEC-H21** | hkit | [Retire the alti Product Snapshot (Subtraction)](apps/hkit/specs/SPEC-H21-retire-alti-product-snapshot.md) | V1 | `implemented-unverified` |
| **SPEC-H22** | hkit | [Retire the alti-era Delivery Harness (Subtraction)](apps/hkit/specs/SPEC-H22-retire-alti-delivery-harness.md) | V1 | `implemented-unverified` |
| **SPEC-H23** | data-ml | [File-Grained Gold Module Health](apps/data-ml/specs/SPEC-H23-file-grained-module-health.md) | V2 | `implemented-unverified` |
| **SPEC-H24** | hkit | [Install Portability and Trace Attribution](apps/hkit/specs/SPEC-H24-install-portability-and-trace-attribution.md) | V2 | `implemented-unverified` |
| **SPEC-H25** | hkit | [Dogfood Cost Regressions (hints, receipts, subagent metrics)](apps/hkit/specs/SPEC-H25-dogfood-cost-regressions.md) | V2 | `implemented-unverified` |
| **SPEC-H26** | hkit | [End-of-Run Verify Gate (auto-verify, receipt cache, subagent links)](apps/hkit/specs/SPEC-H26-end-of-run-verify-gate.md) | V2 | `implemented-unverified` |
| **SPEC-H27** | hkit | [Claude LLM Spans and Antigravity Hook trace_id](apps/hkit/specs/SPEC-H27-claude-llm-spans-and-agy-trace-id.md) | V2 | `implemented-unverified` (real-session evidence E10/E11 open) |
| **SPEC-H28** | hkit | [RED Commit Task Lookup Across Specs (and end-gate reason separator)](apps/hkit/specs/SPEC-H28-red-commit-task-lookup.md) | V2 | `implemented-unverified` |
| **SPEC-H29** | hkit | [Token Reduction Without Losing Round-4 Quality](apps/hkit/specs/SPEC-H29-token-reduction.md) | V2 | `implemented-unverified` |
| **SPEC-H30** | hkit | [AGENTS.md as the Single Instruction File](apps/hkit/specs/SPEC-H30-agents-md-canonical.md) | V2 | `implemented-unverified` |
| **SPEC-H31** | hkit | [Generated Symbol Map as an opencode Root Instruction](apps/hkit/specs/SPEC-H31-symbol-map.md) | V2 | `implemented-unverified` |
| **SPEC-H32-filter** | hkit | [Exclude virtualenv and caches from the generated symbol map](apps/hkit/specs/SPEC-H32-symbol-map-filter.md) | V2 | `implemented-unverified` |
| **SPEC-H33** | hkit | [Bloquear loops de escrita idêntica no pre-hook](apps/hkit/specs/SPEC-H33-write-loop-guard.md) | V2 | `implemented-unverified` |
| **SPEC-H34** | hkit | [Deterministic Post-Compaction Capsule for OpenCode and CLI Hooks](apps/hkit/specs/SPEC-H34-post-compact-capsule.md) | V2 | `implemented-unverified` |
| **SPEC-H35** | hkit | [EGD-Judicious Lite, Passive RED Telemetry, and De-Confounded Probe](apps/hkit/specs/SPEC-H35-egd-judicious-and-deconfounded-probe.md) | E5 | `partial` (AC-4 blocked on funded A/B runs (T04)) |
| **SPEC-H36** | hkit | [Project-Scoped Skill Calibration and Stateless 2-Tool Progressive MCP](apps/hkit/specs/SPEC-H36-project-skill-calibration-and-mcp.md) | E5 | `implemented-unverified` |
| **SPEC-H37** | data-ml | [Feature Catalog and Passive Usage Signal](apps/data-ml/specs/SPEC-H37-feature-catalog-and-usage-signal.md) | V2 | `implemented-unverified` |
| **SPEC-H38** | data-ml | [Feature Toggles with Shadow Mode and Attribution](apps/data-ml/specs/SPEC-H38-feature-toggles-shadow-mode.md) | V2 | `implemented-unverified` |
| **SPEC-H39** | data-ml | [Feature Baseline and Ablation on Real Tasks](apps/data-ml/specs/SPEC-H39-feature-baseline-and-ablation.md) | V2 | `implemented-unverified` |
| **SPEC-H40** | hkit | [Bronze Gate Precision and Hardening (own workspace, read-only shell forms, bypass closures)](apps/hkit/specs/SPEC-H40-bronze-precision.md) | V2 | `implemented-unverified` |
| **SPEC-H41** | data-ml | [Evaluate atlas — Mine Ideas, Measure Alone and With hkit, Decide per Idea](apps/data-ml/specs/SPEC-H41-atlas-evaluation.md) | V2 | `implemented-unverified` |
| **SPEC-H42** | hkit | [OS-Level Read-Only Layer for Bronze Sources](apps/hkit/specs/SPEC-H42-bronze-os-layer.md) | V2 | `implemented-unverified` |
| **SPEC-H43** | hkit | [Bronze Gate Precision for Inline Interpreters and Inert Text](apps/hkit/specs/SPEC-H43-bronze-inline-interpreter-precision.md) | V2 | `implemented-unverified` |
| **SPEC-H43-FIXTURES** | hkit | [SPEC-H43 Fixtures — HG-BRONZE-READONLY False Positives (verbatim)](apps/hkit/specs/SPEC-H43-fixtures.md) | V2 | `implemented-unverified` (data appendix of SPEC-H43) |
| **SPEC-H44** | hkit | [Open Stack Declaration — Pack-Driven Verification for Any Toolchain](apps/hkit/specs/SPEC-H44-project-bootstrap-and-project-scope.md) | V2 | `implemented-unverified` |
| **SPEC-H45** | hkit | [Livebench Round 2 Integration and Line-Budget Scope](apps/hkit/specs/SPEC-H45-livebench-r2-and-line-budget-scope.md) | V2 | `implemented-unverified` |
| **SPEC-H46** | hkit | [Bronze Hints That Name the Cause and Teach the Rewrite](apps/hkit/specs/SPEC-H46-bronze-cause-hints.md) | V2 | `implemented-unverified` |
| **SPEC-H47** | hkit | [Same-Agent, Same-Model Handoff](apps/hkit/specs/SPEC-H47-same-agent-handoff.md) | V2 | `implemented-unverified` |
| **SPEC-H48** | hkit | [Drop a Foreign VIRTUAL_ENV Before Launching an Agent](apps/hkit/specs/SPEC-H48-foreign-virtualenv-leak.md) | V2 | `implemented-unverified` |
| **SPEC-H49** | hkit | [Teach the Re-Read After a Failed Edit](apps/hkit/specs/SPEC-H49-edit-miss-hint.md) | V2 | `implemented-unverified` |
| **SPEC-H50** | hkit | [verify --diff Compares Against the Worktree's Own Base](apps/hkit/specs/SPEC-H50-diff-base-follows-worktree.md) | V2 | `implemented-unverified` |
| **SPEC-H51** | hkit | [Port the LiveBench v3 Local Fixes Onto the Branch](apps/hkit/specs/SPEC-H51-livebench-local-fixes.md) | V2 | `implemented-unverified` |
| **SPEC-H52** | hkit | [Pytest "No Tests Ran" Is Not a Broken Test, and Flat Python Projects Get a Slop Scope](apps/hkit/specs/SPEC-H52-no-tests-and-flat-slop-roots.md) | V2 | `implemented-unverified` |
| **SPEC-H53** | hkit | [Code Quality and Ruff at Stop When code_quality Is Deny](apps/hkit/specs/SPEC-H53-code-quality-at-stop.md) | V2 | `implemented-unverified` |
| **SPEC-H54** | hkit | [Split the Context Advisory Out of loop_guard_state.rs](apps/hkit/specs/SPEC-H54-split-context-advice.md) | V2 | `implemented-unverified` |
| **SPEC-H55** | hkit | [Tier-3 Mutation Testing Covers the Worker's Whole Diff and Joins the Merge Gate](apps/hkit/specs/SPEC-H55-tier3-mutation-in-merge-gate.md) | V2 | `implemented-unverified` |
| **SPEC-H56** | hkit | [Stop-Time Code Quality Counts Only Regressions Against HEAD](apps/hkit/specs/SPEC-H56-stop-quality-counts-only-regressions.md) | V2 | `implemented-unverified` |
| **SPEC-H57** | hkit | [Stop Code Quality Runs After an Auto-Verify Allow](apps/hkit/specs/SPEC-H57-code-quality-after-auto-verify.md) | V2 | `implemented-unverified` |
| **SPEC-H58** | hkit | [Bronze Inline Precision Without New Bypasses](apps/hkit/specs/SPEC-H58-bronze-inline-precision.md) | V1 | `partial` (T03 cross-model review open) |
| **SPEC-H59** | hkit | [Adaptive Project Harness — Setup, Profiles and Metrics](apps/hkit/specs/SPEC-H59-adaptive-project-harness.md) | V2 | `implemented-unverified` |
| **SPEC-H60** | hkit | [Project Evolution Loop — Local Proposals and Core Issue Drafts](apps/hkit/specs/SPEC-H60-project-evolution-loop.md) | V2 | `partial` (T04 once-run report missing) |
| **SPEC-H61** | orchestrator | [Orchestrator and ADLC Boundary — Intent to Deploy with Trust Verification](apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md) | V2 | `partial` (T03/T04 missing) |
| **SPEC-H62** | workshop | [Workshop Runtime — Intent to Escalation, Durable State and Code-Mode Tooling](apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md) | V2 | `implemented-unverified` |
| **SPEC-H63** | hkit | [Observability, Traces and Success Metrics — Tool and Milestone Contract](apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md) | V2 | `partial` (T01-T02 only) |
| **SPEC-H64** | workshop | [CI/CD, Auto-Merge, Post-Merge Learning and Agent Setup](apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md) | V2 | `partial` (auto-merge gates T05-T07 missing) |
| **SPEC-H65** | workshop | [Risk-Tiered Review with JEV, Specialized Elixir Agents and Documentation Role](apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md) | V2 | `implemented-unverified` (T08 metrics unclear) |
| **SPEC-H66** | hkit | [Acceptance Criteria, Verification Recipes and Definition of Done](apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md) | V2 | `partial` (T04-T08 missing) |
| **SPEC-H67** | agent | [Execution Broker — closed-registry host for shimmed agents (replaces Orca-terminal escape)](apps/agent/specs/SPEC-H67-agent-communication-channel.md) | V1 | `implemented-unverified` (T07 missing) |
| **SPEC-H68** | agent | [Agent Runtime — built-in agent with ADLC compatibility (replaces external CLI dependency)](apps/agent/specs/SPEC-H68-agent-runtime-and-adlc-compat.md) | V1 | `implemented-unverified` |
| **SPEC-H69** | hkit | [Multi-Stack Dependency Graph and Diagnostics (GoGraph-inspired)](apps/hkit/specs/SPEC-H69-multi-stack-dependency-graph-and-diagnostics.md) | V2 | `implemented-unverified` |
| **SPEC-H70** | hkit | [Verify Hints and Compiler/Linter Error Guidance](apps/hkit/specs/SPEC-H70-verify-hints-and-compiler-error-guidance.md) | V2 | `implemented-unverified` |
| **SPEC-H71** | agent | [Agent Goal Loop — keep working until verification passes](apps/agent/specs/SPEC-H71-agent-goal-loop-and-verifier-gate.md) | V1 | `partial` (buggy: crashes without --verify, substring DONE, drops last verifier output) |
| **SPEC-H72** | hkit | [Monorepo Harness Config — `.harness/` root and per-app configs](apps/hkit/specs/SPEC-H72-monorepo-harness-config.md) | V2 | `implemented-unverified` |
| **SPEC-H73** | agent | [Minimal Agent Product — Separate Elixir Core, Extension Bus, Agent-First API and Parity Extensions](apps/agent/specs/SPEC-H73-minimal-agent-product.md) | V2 | `stub` |
| **SPEC-H74** | workshop | [Workshop V2 — Local Server, Pipeline Stages, hkit Bridge, Observability and Evals over the Agent](apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md) | V2 | `stub` (Judge is fail-closed; other parts are still stubs) |
| **SPEC-H75** | hkit | [hkit Dogfood Baseline, Local Install, Shared Observability and Per-Stack Craft](apps/hkit/specs/SPEC-H75-hkit-dogfood-and-observability.md) | V2 | `partial` (buggy: baseline gate inverted, metrics hard-coded) |
| **SPEC-H76** | workshop | [Autonomous Intake, Decision Inbox, Plan Review and Diagram Specs](apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md) | V2 | `partial` (server never started; no tests) |
| **SPEC-H77** | workshop | [Decision Ladder and Local Classifiers](apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md) | V2 | `stub` |
| **SPEC-H78** | agent | [Memory and Open Knowledge (OKF) for Agent and Workshop](apps/agent/specs/SPEC-H78-memory-and-okf-knowledge.md) | V2 | `stub` |
| **SPEC-H79** | hkit | [Docs by App, Flexible Epic/Spec, Required Task](apps/hkit/specs/SPEC-H79-docs-by-app-and-task-required.md) | - | `partial` (no task; risk/docs globs miss docs/apps/*/specs) |
| **SPEC-H80** | hkit | [English-only repos, Intent + Verified Result PRs, PR artifacts](apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md) | - | `partial` (approved; §7 step 2 in both repos (PR template, AGENTS.md, rubric v3); renderer, intents and doc translation pending) |
| **SPEC-H81** | hkit | [Run Record, Counterfactual Verification and Cost Tracking](apps/hkit/specs/SPEC-H81-run-record-and-counterfactual-verification.md) | MVP | `verified` |
| **SPEC-R1** | agent | [Rename Agent app to Cavaco (fixes clash with Elixir's built-in Agent)](apps/agent/specs/SPEC-R1-rename-agent-to-cavaco.md) | V2 | `implemented-unverified` (rename merged in PR #61) |
| **SPEC-R2** | workshop | [Rename Orchestrator/Workshop to Baixo](apps/workshop/specs/SPEC-R2-rename-orchestrator-to-baixo.md) | V2 | `draft` |
| **SPEC-R3** | hkit | [Rename hkit to Barulho (Rust Core/CLI)](apps/hkit/specs/SPEC-R3-rename-hkit-to-barulho.md) | V2 | `draft` |
| **SPEC-R4** | hkit | [Afina Subcommand — Adaptive Harness Bootstrap & Evolution](apps/hkit/specs/SPEC-R4-afina-subcommand.md) | V2 | `draft` |
| **SPEC-R5** | hkit | [Clave Secrets Vault — Encrypted Credentials at Runtime](apps/hkit/specs/SPEC-R5-clave-secrets-vault.md) | V2 | `draft` |
<!-- spec-status:end -->

> **ID collision note (2026-11-29, resolved):** `SPEC-H34` on `main` is the Post-Compact Capsule spec (PR #33), while the E5 skill-calibration / MCP document was renamed to **SPEC-H36** (commits `d0af6b3` + `f1c1e0a`) before this merge, so no duplicate ID remains. ADR-H06 is **Proposed** pending measured H35 AC-4 evidence.

> **R-spec note (2026-12-22):** R1–R5 are the Barulho universe rename specs. Priority: R1 (cavaco) → R5 phase 1 (Cavaco.Secrets + hkit gate) → R2 (baixo) → R3 (barulho) → R5 phase 2 (clave CLI/vault) → R4 (afina). Each spec updates ALL references with grep-based and REAL verification ACs. Compatibility aliases for at least one milestone. GitHub repo rename is an owner action.

## 4. Delivered & Legacy Engineering Specs (`specs/`)

- Core & Telemetry: [ws1-otel-core](../specs/ws1-otel-core.md), [ws2-hkit-run](../specs/ws2-hkit-run.md), [ws3-adapters-opencode](../specs/ws3-adapters-opencode.md), [ws3-adapters-pi](../specs/ws3-adapters-pi.md), [ws3-adapters-dsh](../specs/ws3-adapters-dsh.md), [ws4-catalogs](../specs/ws4-catalogs.md), [ws5-ptop](../specs/ws5-ptop.md), [ws6-route](../specs/ws6-route.md), [ws7-eval](../specs/ws7-eval.md)
- Composition & Ratchet: [hkit-revamp-composition](../specs/hkit-revamp-composition.md), [efficiency-verifier-ratchet](../specs/efficiency-verifier-ratchet.md), [self-improvement](../specs/self-improvement.md), [dream-loop](../specs/dream-loop.md), [dream-loop-observability](../specs/dream-loop-observability.md)

## 5. Verification Reports (`docs/reports/`)

- Daily repository audits (`docs/audit/`): one report per round, [HISTORY](audit/HISTORY.md) with the scores of every round; latest: [2026-12-25](audit/2026-12-25.md).
- cargo test vs cargo-nextest (2026-12-22): [warm 54 s vs 30 s on 898 tests, 3/3 green each; adopted in this repo's CI](reports/2026-12-22-nextest-measure.md).
- Repository audit (2026-12-22): [scores 0–10 for architecture, code, tests, vision, docs and AI readiness, with rubric, evidence and prioritized suggestions](reports/2026-12-22-repo-audit.md).
- Specs/tasks JUDGE (2026-12-21): [SPEC-H73..H75 + 21 tasks round 1 BLOCK, fixes and round 2 PASS](reports/2026-12-21-specs-tasks-judge.md).

- Docs and diagram tools research (2026-12-19): [comparativo de ferramentas com estrelas do GitHub, testes reais com Mermaid/D2/PlantUML/MkDocs/Repomix/Gitingest/Graphify e recomendação](reports/2026-12-19-docs-tools-research.md).
- Docs tools scorecard (2026-12-19): [rank determinístico + rubricas qualitativas para humanos e agentes, bom/ruim de cada ferramenta e lições para a nossa](reports/2026-12-19-docs-tools-scorecard.md).
- SPEC-H05 execution & harness usage: [2026-11-26-spec-h05-harness-usage-report.md](reports/2026-11-26-spec-h05-harness-usage-report.md) (T00–T12 done, open decisions listed).
- SPEC-H44 T00: [2026-12-06-foreign-stack-fixture.md](reports/2026-12-06-foreign-stack-fixture.md) (Go fixture: `HG-CONFIG-INVALID` first, silent pack skip measured, `--layer contract` does not bypass it).
- SPEC-H44 T01: [2026-12-07-spec-h44-t01-open-stacks.md](reports/2026-12-07-spec-h44-t01-open-stacks.md) (AC-1..AC-5 green, ratchet PASS, 656 Rust + 472 Python stack tests plus path-scoped rules when touched; Go and Ruby fixtures, eight diff-selection cases, contract RED-marker and pack `format_commands`/`work_dir_manifests` follow-ups).
- Feature-value study (SPEC-H37/H39/H41): [usage signal](reports/2026-12-01-feature-usage-signal.md), [baseline](reports/2026-12-02-feature-baseline.md), [ablation](reports/2026-12-02-feature-ablation.md), [completion proof](reports/2026-12-04-completion-proof.md), [atlas A/B](reports/2026-12-02-atlas-ab.md); Bronze OS spike [2026-12-02-bronze-os-spike.md](reports/2026-12-02-bronze-os-spike.md); branch triage [2026-12-07-branch-triage.md](reports/2026-12-07-branch-triage.md).
- Latest calibration: [2026-11-25-hkit-loop-guard-and-gate-hardening.md](reports/2026-11-25-hkit-loop-guard-and-gate-hardening.md) (`dogfood-r5` 4/4 PASS, 0 compactions, `-82.3%` active tokens).
- External idea references (2026-12-16): [DocSmith, Strands Agents, FreeHand, PageIndex, AI Agents for Beginners, Trail Code and the llm-homelab mini orchestrator](reports/2026-12-16-external-idea-references.md) (survey only, no adoption decision).
- Harness and ADLC research (2026-12-16): [ordered notes — harness first, then orchestrator/ADLC, draft loop and open questions](reports/2026-12-16-harness-and-adlc-research.md).
- Formal verification and AI testing (2026-12-16): [property tests, fuzzing, DST, Kani/Miri, TLA+, plus agent evals and adversarial security testing](reports/2026-12-16-formal-verification-and-ai-testing.md).
- Lauren Tan reference (2026-12-16): [All Code Is Slop (Except Mine) — inverse trust pyramid, code is memory, runtime/formal verification, do not automate a bad loop](reports/2026-12-16-lauren-tan-reference.md).
- Elixir and LLM coding (2026-12-16): [AutoCodeBench critique, Elixir 1.20 types, ElixirLS/Tidewave tooling and Gauntlet findings](reports/2026-12-16-elixir-and-llm-coding.md).
- Conversation decisions and open questions (2026-12-16): [decided direction, proposals and the owner decisions still needed](reports/2026-12-16-conversation-decisions-and-open-questions.md).
- Open questions round 2 (2026-12-16): [owner answers, SQLite/sandbox/Mix/eval/version research, escalation defaults, dream ownership and first-slice tasks](reports/2026-12-16-open-questions-round2.md).
- Open questions round 4 (2026-12-16): [MVP decisions for SPEC-H61..H66 and the prioritized MVP task plan](reports/2026-12-16-open-questions-round4-mvp-decisions.md).
- Observability and metrics research (2026-12-16): [agent observability talks, OTel GenAI status, signals/evals, metrics, LangChain/LangSmith reference](reports/2026-12-16-observability-and-metrics-research.md).
- Elixir stages and docs boundary (2026-12-16): [Elixir lifecycle stages, JEV review, docs role vs Tucupi, intent-first design gate](reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md).
- Web research addendum (2026-12-16): [JEV-as-a-Judge evidence, spec/intent-driven workflows, Elixir tooling, hot reload/watch pitfalls, UX screenshots/video/traces, OKF v0.3](reports/2026-12-16-web-research-addendum.md).
- Design set round 3 validation (2026-12-16): [Claude Opus 5.5 review, blockers and applied fixes](reports/2026-12-16-design-set-round3-validation.md).
- Prior milestones: [v3-visao-ideal-findings.md](reports/v3-visao-ideal-findings.md), [v2-self-improvement-findings.md](reports/v2-self-improvement-findings.md), [wave8-closing-vision-findings.md](reports/wave8-closing-vision-findings.md), [wave9-final-polish-findings.md](reports/wave9-final-polish-findings.md).
