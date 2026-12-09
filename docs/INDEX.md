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
updated: 2026-12-08T00:00:00Z
---

# Documentation Index — `agent-harness` (`hkit`)

Start with [AGENTS.md](../AGENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md), and [CONVENTIONS.md](../CONVENTIONS.md) for active invariants and module boundaries.

## 1. Vision & Architecture

- [VISION_AND_MVP.md](../VISION_AND_MVP.md): Delivered baseline roadmap (`MVP-0 → MVP-1 → V1 → V2 → Visão Ideal` / Wave 8).
- [ARQ-H01 — Adaptive & Judged Harness Vision (Post-Wave 8)](architecture/ARQ-H01-adaptive-harness-vision.md): Next-horizon architecture combining `hkit` deterministic execution guards (Degrau 0), opt-in `mise` / CI PR Scorecard + JEV/System-2 Judge Cascade (Degrau 1), and offline `Harness²`-style recursive calibration + Experience Library (Degrau 2), configured in `.hkit/`.
- [ARQ-H02 — Foreign-Toolchain Repos: Intent (rev. 3)](architecture/ARQ-H02-project-archetype-intent.md): Intent only (no decision). Claims `hkit` assumes one repo = one of three toolchains; five measurable properties a fourth toolchain must satisfy through the existing `verify` path. Revision 3 accepts both 2026-12-06 `FAIL` verdicts and cuts the archetype taxonomy, project identity, per-project storage, the parallel `bootstrap` and revision 2's doctor/detection extras. Mechanism in [SPEC-H44](specs/SPEC-H44-project-bootstrap-and-project-scope.md).

## 2. Decisions (`docs/adr/`)

- [ADR-H01 — Rust Functional Core and Polyglot Stack Split](adr/ADR-H01-rust-functional-core-and-polyglot-split.md)
- [ADR-H02 — Harness Medallion and Self-Improvement Loop](adr/ADR-H02-harness-medallion-and-self-improvement-loop.md)
- [ADR-H03 — Dynamic Model Pools, Laya, and Mandatory Structs](adr/ADR-H03-dynamic-model-pools-laya-and-mandatory-structs.md)
- [ADR-H04 — Verification UX, Receipts, and Anti-Slop Ratchet](adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md)
- [ADR-H05 — OS-Level Bronze Jail for hkit's Own Readers](adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md)
- [ADR-H06 — Stateless Progressive MCP for Project-Evolving Skills (Amends ADR-H04 #1)](adr/ADR-H06-progressive-project-skills-mcp.md)

## 3. Active & Next-Horizon Specifications (`docs/specs/`)

| ID | Stage / Scope | Specification | Default / Status |
|---|---|---|---|
| **SPEC-H01** | **E1** · Degrau 1 (`mise` / CI / PR) | [PR Scorecard & Judge Cascade (`JEV -> System-2`)](specs/SPEC-H01-pr-scorecard-and-judge-cascade.md) | Off unless `.hkit/judge.yaml` sets `enabled: true` (`advisory` first) |
| **SPEC-H02** | **E2** · Foundation (`Harness²` Sandbox) | [Versioned Candidate Surface & Evidence Workspace](specs/SPEC-H02-editable-surface-and-evidence.md) | Offline builder; proposers write only `versions/` |
| **SPEC-H03** | **E3** · Degrau 2 (`Propose -> Probe -> Compose`) | [Offline Recursive Harness Optimization](specs/SPEC-H03-recursive-propose-probe-compose.md) | Off unless `.hkit/harness2.yaml` enables; disposable worktrees |
| **SPEC-H04** | **E4** · Degrau 2 (`Library` + Weekly Cadence) | [Experience Library & Periodic Calibration Job](specs/SPEC-H04-experience-library-and-periodic-calibration.md) | Off by default; `report_only` default, `draft_pr` opt-in |
| **SPEC-H05** | Parity & State Hardening | [Multi-Agent Parity, Sharded Locked State & Rust Tool Spans](specs/SPEC-H05-multi-agent-parity-and-state-hardening.md) | Drafted (`main` @ `f2dc391`, audited by Opus 5.5) |
| **SPEC-H06** | SDLC & Anti-Slop Gates | [SDLC Doc Chain, Task Contracts & Anti-Slop Gates](specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md) | Implemented on EduardoShibukawa/ghostshark |
| **SPEC-H07** | Product-Repo Portability | [Contracts, RED Markers & Slop Ratchet for Product Repos](specs/SPEC-H07-product-repo-portability-for-contracts.md) | Implemented (PR #3, from the alti dogfood) |
| **SPEC-H08** | Hooks Gate Deliverables | [Hooks Gate Deliverables, Not Thinking](specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md) | Implemented on EduardoShibukawa/spec-h08 |
| **SPEC-H09** | Bronze Reads & Staged Commits | [Bronze Reads by Shell and Staged Verify-then-Commit](specs/SPEC-H09-bronze-reads-and-staged-commits.md) | Implemented on EduardoShibukawa/spec-h09 |
| **SPEC-H10** | Closed Bronze Shell Check | [Closed Bronze Shell Check](specs/SPEC-H10-closed-bronze-shell-check.md) | Implemented on EduardoShibukawa/spec-h10 |
| **SPEC-H11** | Fewer Bronze False Denials | [Fewer Bronze False Denials and Root Format Drift](specs/SPEC-H11-bronze-false-denials.md) | Implemented on EduardoShibukawa/spec-h11 |
| **SPEC-H12** | Bronze Jail (OS level) | [OS-Level Bronze Jail for the Medallion ETL](specs/SPEC-H12-bronze-jail-for-medallion.md) | Implemented on EduardoShibukawa/spec-h12 (macOS `sandbox-exec`) |
| **SPEC-H13** | UI Layer Design Spec | [UI Layer Passes the Design Spec to the Visual Judge](specs/SPEC-H13-ui-layer-design-spec.md) | Implemented on EduardoShibukawa/spec-h13 (from the alti dogfood) |
| **SPEC-H14** | Context-Budget Advisory | [Context-Budget Advisory on PostToolUse](specs/SPEC-H14-context-budget-advisory.md) | Implemented on EduardoShibukawa/spec-h14; off unless `harness.yaml` sets `context_budget` |
| **SPEC-H15** | Dogfood Telemetry & Commit Flow | [Clean Test Telemetry, Kept Worker Events, Commit-Proof Receipts](specs/SPEC-H15-dogfood-telemetry-and-commit-flow.md) | Implemented on EduardoShibukawa/spec-h15 |
| **SPEC-H16** | Context Budget on All Hosts | [Context-Budget Advisory for OpenCode, Antigravity and the Owner](specs/SPEC-H16-context-budget-on-all-hosts.md) | Implemented on EduardoShibukawa/spec-h16; off unless `harness.yaml` sets `context_budget` |
| **SPEC-H17** | Agy Post Contract & Hygiene | [Antigravity PostToolUse Contract and Harness Hygiene](specs/SPEC-H17-agy-post-contract-and-harness-hygiene.md) | Implemented on EduardoShibukawa/spec-h17 |
| **SPEC-H18** | alti Dogfood Findings | [Bronze Read-Only Git and Project Slop Budget](specs/SPEC-H18-alti-dogfood-findings.md) | Implemented on EduardoShibukawa/spec-h18 (from the alti dogfood) |
| **SPEC-H19** | Laya Cold Start & Model Windows | [Laya Cold Start Stays Free and Context Budget per Model Window](specs/SPEC-H19-laya-cold-start-and-model-context-windows.md) | Implemented on EduardoShibukawa/spec-h19; windows from OpenCode or a built-in Claude/Gemini table |
| **SPEC-H20** | Curate Project Scope & File Hotspots | [Curate Mines Its Own Project and Lists Only File Hotspots](specs/SPEC-H20-curate-project-scope-and-file-hotspots.md) | Implemented on EduardoShibukawa/spec-h20 (from the post-H19 alti dogfood) |
| **SPEC-H21** | Retire alti Product Snapshot | [Retire the alti Product Snapshot (Subtraction)](specs/SPEC-H21-retire-alti-product-snapshot.md) | Implemented on EduardoShibukawa/spec-h21; `src/`, `common/`, product tests and alti-only harness scripts deleted |
| **SPEC-H22** | Retire alti-era Delivery Harness | [Retire the alti-era Delivery Harness (Subtraction)](specs/SPEC-H22-retire-alti-delivery-harness.md) | Implemented on EduardoShibukawa/spec-h22; `harness/scripts`, `harness/skills`, `agent-settings.json`, `harness/governance` deleted |
| **SPEC-H23** | File-Grained Module Health | [File-Grained Gold Module Health](specs/SPEC-H23-file-grained-module-health.md) | Implemented on EduardoShibukawa/spec-h23; Gold `module_health` keys on files touched by fix/revert commits |
| **SPEC-H24** | Install Portability & Trace Attribution | [Install Portability and Trace Attribution](specs/SPEC-H24-install-portability-and-trace-attribution.md) | Implemented on EduardoShibukawa/spec-h24; `hkit-data` as `uv tool` with packaged schemas, no compile-time `data-ml` path, build SHA in `--version`/doctor, `--agent` in shims, real `hkit.verify` duration, canonical `code.function` |
| **SPEC-H25** | Dogfood Cost Regressions | [Dogfood Cost Regressions (hints, receipts, subagent metrics)](specs/SPEC-H25-dogfood-cost-regressions.md) | Implemented on EduardoShibukawa/spec-h25; edit hints off by default, one-time receipt reminder, subagent + cache-miss metrics, `--live` collector deleted, observed model in wrap `meta.json`, `--standalone` on every opencode CLI call |
| **SPEC-H26** | End-of-Run Verify Gate | [End-of-Run Verify Gate (auto-verify, receipt cache, subagent links)](specs/SPEC-H26-end-of-run-verify-gate.md) | Implemented on spec-h26; worker_done/stop run `hkit verify --diff` on hosts that can wait (opencode), PASS-receipt cache, receipt reminder deleted, synthetic/`content` subagent links |
| **SPEC-H27** | Claude LLM Spans & AGY trace_id | [Claude LLM Spans and Antigravity Hook trace_id](specs/SPEC-H27-claude-llm-spans-and-agy-trace-id.md) | Draft placeholder (carried from SPEC-H24 Non-Goals) |
| **SPEC-H28** | RED Commit Task Lookup | [RED Commit Task Lookup Across Specs](specs/SPEC-H28-red-commit-task-lookup.md) | Implemented on spec-h28 (stacked on spec-h26); RED exception checks every `docs/tasks/*/Tnn.md` and accepts `test(<SPEC> Tnn): RED`; end-gate FAIL reason separator |
| **SPEC-H29** | Token Reduction | [Token Reduction Without Losing Round-4 Quality](specs/SPEC-H29-token-reduction.md) | Active (PR #26, alti PR #42); kept: word-boundary `sk-`/`ghp_` argv check, `cargo test -q`, brief rules, alti export quiet (lever A); reverted after round 5: shell search hints (D) and the alti CLAUDE.md row (B) |
| **SPEC-H30** | AGENTS.md Canonical | [AGENTS.md as the Single Instruction File](specs/SPEC-H30-agents-md-canonical.md) | Active (PR #27 merged 2026-11-28, `b39b22a`; alti branch `spec-h30-alti` @ `49289cd`); AGENTS.md canonical + `@AGENTS.md` CLAUDE.md stub; budget counts the larger file; drift ratchet; agent-harness + alti migrate |
| **SPEC-H31** | Token Reduction (symbol map) | [Generated Symbol Map as an opencode Root Instruction](specs/SPEC-H31-symbol-map.md) | Active (T01–T03 via PR #28; T04 measurement on alti) |
| **SPEC-H32** | Symbol-map filter | [Exclude virtualenv and caches from the generated symbol map](specs/SPEC-H32-symbol-map-filter.md) | Active (owner approved 2026-11-28 closeout, item 1 of 2) |
| **SPEC-H33** | Write-loop guard (pre-hook) | [Bloquear loops de escrita idêntica no pre-hook](specs/SPEC-H33-write-loop-guard.md) | Active (owner approved; PRs #30/#31 merged; spec file on `main`) |
| **SPEC-H34** | Post-compaction capsule | [Deterministic Post-Compaction Capsule for OpenCode and CLI Hooks](specs/SPEC-H34-post-compact-capsule.md) | Implemented (PR #33) |
| **SPEC-H37** | Feature Catalog & Usage Signal | [Feature Catalog and Passive Usage Signal](specs/SPEC-H37-feature-catalog-and-usage-signal.md) | Delivered (H37 merged `2669fba`); F0+F1 of the feature-value study: `feature_catalog.json`, cleaned hook-telemetry miner, precision sample ([report](reports/2026-12-01-feature-usage-signal.md)) |
| **SPEC-H38** | Feature Toggles & Shadow Mode | [Feature Toggles with Shadow Mode and Attribution](specs/SPEC-H38-feature-toggles-shadow-mode.md) | Delivered (PR #38, P2 fixes #53); F2: `features:` off/shadow/deny per group, checked at each gate source, `features_profile` in events and receipts |
| **SPEC-H39** | Feature Baseline & Ablation | [Feature Baseline and Ablation on Real Tasks](specs/SPEC-H39-feature-baseline-and-ablation.md) | Delivered (T04–T06); no arm differs significantly; `completion_proof` = remove candidate on cost (T05) but T06 inconclusive (no task elicited a defect), stays `deny` ([baseline](reports/2026-12-02-feature-baseline.md), [ablation](reports/2026-12-02-feature-ablation.md), [T06](reports/2026-12-04-completion-proof.md)) |
| **SPEC-H40** | Bronze Precision & Hardening | [Bronze Gate Precision and Hardening](specs/SPEC-H40-bronze-precision.md) | Active (merged #40); closes false denials and bypasses in `HG-BRONZE-READONLY` (host plumbing, home/glob/ancestor spellings, `cd`/`for` teaching hint); precision replay 0.32 → 0.50; AC-1..AC-4 cited in the Bronze suites |
| **SPEC-H41** | atlas Evaluation | [Evaluate atlas: Mine Ideas, Measure Alone and With hkit, Decide per Idea](specs/SPEC-H41-atlas-evaluation.md) | Delivered (T01–T04, #48, #54); none/hkit/atlas/hkit+atlas intervals all overlap on Claude Haiku ([idea map](reports/2026-12-01-atlas-idea-map.md), [A/B](reports/2026-12-02-atlas-ab.md)) |
| **SPEC-H44** | Open Stack Declaration | [Open Stack Declaration — Pack-Driven Verification for Any Toolchain](specs/SPEC-H44-project-bootstrap-and-project-scope.md) | Active rev. 4 (T01 verified, task [T01](tasks/SPEC-H44/T01.md), [report](reports/2026-12-07-spec-h44-t01-open-stacks.md)); paired with [ARQ-H02](architecture/ARQ-H02-project-archetype-intent.md). One atomic slice after T00: open `stacks` in both schemas, `verify_commands` as a map, merged built-in packs, pack-declared `manifests` and counting enum, fail-closed unknown stack in `verify` and in the production scoped-receipt paths (`hook.rs` untouched). Archetypes, project identity, per-project storage and `hkit bootstrap` withdrawn |
| **SPEC-H45** | Livebench r2 & Line-Budget Scope | [Livebench Round 2 Integration and Line-Budget Scope](specs/SPEC-H45-livebench-r2-and-line-budget-scope.md) | Delivered on `EduardoShibukawa/analisar-estado-agent-harness` (2026-12-08, T01 `925a296`, T02 `247b478`); `harness/` joins the slop ratchet roots, PostToolUse file-budget hint, Pi settle fix `01581cc`; Bronze inline FPs split out (WIP `f0a5712` opened bypasses) |
| **SPEC-H46** | Bronze Cause Hints (A6) | [Bronze Hints That Name the Cause and Teach the Rewrite](specs/SPEC-H46-bronze-cause-hints.md) | Implemented on `EduardoShibukawa/analisar-estado-agent-harness` (2026-12-08, AC-4 replay: 0 decision diffs); decisions frozen, hint/reason strings only, plus a frozen `bronze_dynamic.rs` regression suite; r1 precision exemptions rejected by review (9 bypass classes) |
| **SPEC-H47** | Same-Agent Handoff | [Same-Agent, Same-Model Handoff](specs/SPEC-H47-same-agent-handoff.md) | Delivered (2026-12-08, T01 `2f2fcc2`, T02 `1ee86e6`, T03 `6292e38`); context-budget advisory names `--agent`/`--model` of the running session (`ORCA_AGENT` + observed model); Pi starts reporting context usage; handoff at 40% of min(`tokens`, window), advisory logged as `context_budget` |
| **SPEC-H48** | Foreign VIRTUAL_ENV Leak | [Drop a Foreign VIRTUAL_ENV Before Launching an Agent](specs/SPEC-H48-foreign-virtualenv-leak.md) | Delivered and installed (2026-12-08, `d2422e2`; post-merge check passes); agent shim + feature_ab runner drop a VIRTUAL_ENV from another worktree (136 uv warnings in 97 sessions, AgentsView A2) |
| **SPEC-H49** | Edit-Miss Hint | [Teach the Re-Read After a Failed Edit](specs/SPEC-H49-edit-miss-hint.md) | Delivered (2026-12-08, T01 `d3b707e`, T02 `678c12b`; spec stays `draft`, AC-1 is cited only in `loop_guard.rs`); post-failure hint for `oldString` misses (248, opencode) and no-op edits (39), `anti_loop` group (AgentsView A7) |
| **SPEC-H50** | Diff Base Follows Worktree | [verify --diff Compares Against the Worktree's Own Base](specs/SPEC-H50-diff-base-follows-worktree.md) | Delivered (2026-12-08, T01 `619d13a` `fd2bfe2` `0af4dc8`; spec stays `draft`, AC-1 lacks a test citation); `branch.<name>.base` (Orca) before `main`/`origin/main`, so stacked workers stop tripping `HG-BRONZE-OS-NESTED-VERIFY` on owner-verified parent commits |
| **SPEC-H51** | LiveBench Local Fixes | [Port the LiveBench v3 Local Fixes Onto the Branch](specs/SPEC-H51-livebench-local-fixes.md) | Delivered (2026-12-08, T01 `fb6162e`, T02 `1b48298`); stackless verify_rules count as tests, PostToolUse code-quality hint in `post_quality.rs`; the Bronze relaxation was rejected by review R01 (60 P0 bypasses); spec stays `draft` (AC-2, AC-3 lack test citations) |
| **SPEC-H52** | No-Tests & Flat Slop Roots | [Pytest "No Tests Ran" Is Not a Broken Test, and Flat Python Projects Get a Slop Scope](specs/SPEC-H52-no-tests-and-flat-slop-roots.md) | Delivered (2026-12-08, T01 `63ad606`, T02 `045eff7`); no-tests is its own case, flat-root slop scope fallback; spec stays `draft` (AC-2 is cited only in `hooks.rs`) |
| **SPEC-H53** | Code Quality at Stop | [Code Quality and Ruff at Stop When code_quality Is Deny](specs/SPEC-H53-code-quality-at-stop.md) | Active (2026-12-08, T01 `fbd9421`, T02 `c815e9b`); `HG-STOP-CODE-QUALITY` on changed files + ruff |
| **SPEC-H54** | Split Context Advice | [Split the Context Advisory Out of loop_guard_state.rs](specs/SPEC-H54-split-context-advice.md) | Delivered (2026-12-08, `ec59df6`); `context_advice.rs`; spec stays `draft` until AC-1 gets a test citation |
| **SPEC-H55** | Tier-3 Mutation in Merge Gate | [Tier-3 Mutation Testing Covers the Worker's Whole Diff and Joins the Merge Gate](specs/SPEC-H55-tier3-mutation-in-merge-gate.md) | Active (2026-12-08, T01 `1c9c549`, T02 `a622184`); `hkit verify --tier3` mutates the whole diff vs the worktree base (`cargo-mutants`), lists survivors |
| **SPEC-H56** | Stop Quality Counts Regressions | [Stop-Time Code Quality Counts Only Regressions Against HEAD](specs/SPEC-H56-stop-quality-counts-only-regressions.md) | Active (2026-12-08, T01 `d99840e`, T02 `324741f`); compares each changed file with its HEAD blob; `#[cfg(test)]` attribute runs are not suppressions |
| **SPEC-H57** | Code Quality After Auto-Verify | [Stop Code Quality Runs After an Auto-Verify Allow](specs/SPEC-H57-code-quality-after-auto-verify.md) | Active (2026-12-08, T01 `df0fb4e`); re-runs the stop code-quality check when `end_gate` turns a skipped completion_proof deny into an allow |
| **SPEC-H42** | Bronze OS Layer | [OS-Level Read-Only Layer for Bronze Sources](specs/SPEC-H42-bronze-os-layer.md) | Delivered (merged #46: spike, Seatbelt profile via hkit shims for foreign repos, per-host doctor, replay test); spec stays `draft` because AC-1 is a spike report with no test citation |
| **SPEC-H43** | Bronze inline-interpreter precision | [Bronze Gate Precision for Inline Interpreters and Inert Text](specs/SPEC-H43-bronze-inline-interpreter-precision.md) | Active (merged #50/#51); inline scripts, heredocs, `/.` suffixes and grep patterns no longer false-deny; precision replay 12 → 0 denies with 0 new denies; AC-1..AC-5 cited in `bronze_inline`, `bronze_heredoc`, `bronze_h43_fix` and `test_bronze_replay.py` |
| **SPEC-H36** | **E5** · Project Skills & Progressive MCP | [Project-Scoped Skill Calibration & Stateless 2-Tool MCP](specs/SPEC-H36-project-skill-calibration-and-mcp.md) | Draft; closes E4 `add_entry` schema gap, adds `.hkit/skills/` surface, `hkit-mcp` (2 meta-tools, `<= 400` turn-1 tokens) |
| **SPEC-H35** | **E5** · EGD Lite & De-Confounded Eval | [EGD-Judicious Lite, Passive RED Telemetry & De-Confounded Probe](specs/SPEC-H35-egd-judicious-and-deconfounded-probe.md) | Draft; fixes `3/21` doc count, adds `test_after` arm + strips hints in `egd_probe`, pilots `egd_judicious` Lite in `worker_brief.md` |

> **ID collision note (2026-11-29, resolved):** `SPEC-H34` on `main` is the Post-Compact Capsule spec (PR #33), while the E5 skill-calibration / MCP document was renamed to **SPEC-H36** (commits `d0af6b3` + `f1c1e0a`) before this merge, so no duplicate ID remains. ADR-H06 is **Proposed** pending measured H35 AC-4 evidence.

## 4. Delivered & Legacy Engineering Specs (`specs/`)

- Core & Telemetry: [ws1-otel-core](../specs/ws1-otel-core.md), [ws2-hkit-run](../specs/ws2-hkit-run.md), [ws3-adapters-opencode](../specs/ws3-adapters-opencode.md), [ws3-adapters-pi](../specs/ws3-adapters-pi.md), [ws3-adapters-dsh](../specs/ws3-adapters-dsh.md), [ws4-catalogs](../specs/ws4-catalogs.md), [ws5-ptop](../specs/ws5-ptop.md), [ws6-route](../specs/ws6-route.md), [ws7-eval](../specs/ws7-eval.md)
- Composition & Ratchet: [hkit-revamp-composition](../specs/hkit-revamp-composition.md), [efficiency-verifier-ratchet](../specs/efficiency-verifier-ratchet.md), [self-improvement](../specs/self-improvement.md), [dream-loop](../specs/dream-loop.md), [dream-loop-observability](../specs/dream-loop-observability.md)

## 5. Verification Reports (`docs/reports/`)

- SPEC-H05 execution & harness usage: [2026-11-26-spec-h05-harness-usage-report.md](reports/2026-11-26-spec-h05-harness-usage-report.md) (T00–T12 done, open decisions listed).
- SPEC-H44 T00: [2026-12-06-foreign-stack-fixture.md](reports/2026-12-06-foreign-stack-fixture.md) (Go fixture: `HG-CONFIG-INVALID` first, silent pack skip measured, `--layer contract` does not bypass it).
- SPEC-H44 T01: [2026-12-07-spec-h44-t01-open-stacks.md](reports/2026-12-07-spec-h44-t01-open-stacks.md) (AC-1..AC-5 green, ratchet PASS, 656 Rust + 472 Python stack tests plus path-scoped rules when touched; Go and Ruby fixtures, eight diff-selection cases, contract RED-marker and pack `format_commands`/`work_dir_manifests` follow-ups).
- Feature-value study (SPEC-H37/H39/H41): [usage signal](reports/2026-12-01-feature-usage-signal.md), [baseline](reports/2026-12-02-feature-baseline.md), [ablation](reports/2026-12-02-feature-ablation.md), [completion proof](reports/2026-12-04-completion-proof.md), [atlas A/B](reports/2026-12-02-atlas-ab.md); Bronze OS spike [2026-12-02-bronze-os-spike.md](reports/2026-12-02-bronze-os-spike.md); branch triage [2026-12-07-branch-triage.md](reports/2026-12-07-branch-triage.md).
- Latest calibration: [2026-11-25-hkit-loop-guard-and-gate-hardening.md](reports/2026-11-25-hkit-loop-guard-and-gate-hardening.md) (`dogfood-r5` 4/4 PASS, 0 compactions, `-82.3%` active tokens).
- Prior milestones: [v3-visao-ideal-findings.md](reports/v3-visao-ideal-findings.md), [v2-self-improvement-findings.md](reports/v2-self-improvement-findings.md), [wave8-closing-vision-findings.md](reports/wave8-closing-vision-findings.md), [wave9-final-polish-findings.md](reports/wave9-final-polish-findings.md).
