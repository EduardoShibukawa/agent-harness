---
type: Report
title: "Design Set Round 3 Validation — Workers, Blockers and Applied Fixes"
date: 2026-12-16
status: reference
rag_index: false
tags: [validation, review, design-set, ci-cd, auto-merge, jev, design-gate, docs]
related:
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
---

# Design Set Round 3 Validation (2026-12-16)

Independent read-only review by Claude Opus 5.5 (Orca terminal session
`eeb9f98b-a550-4127-935b-ff10ea10fb06`, effort high). Scope: ADR-H10..H12,
SPEC-H63..H66, the observability/Elixir-stages/web-research reports, VISION_AND_MVP,
docs/INDEX, ARQ-H03 and SPEC-H61/62. Links/frontmatter `related:` paths resolved.

## Verdict

"Accept with fixes": direction matches the owner requirements (observability/metrics,
LangChain reference, program milestones, CI/CD with PRs/auto-merge, `mise`/`bun`,
post-merge learning, agent-run setup, JEV risk/review, intent-first design agent and
JUDGE gate before tasks, specialized Elixir stage agents, docs role with Tucupi separate,
AC recipes/DoD, UX screenshots/video/traces, fast loop/hot reload). Blockers were
inconsistencies or unsafe edges, not a direction reversal.

## Blockers found and applied

1. **B1 — high-risk autonomy conflict:** high risk was L1 in some docs and L2/exception
   in others. Fixed to: critical always L1; high L1 in MVP and L2 in V1 with human
   approval; high/critical never auto-merge; removed "owner exception" clause.
2. **B2 — risk floor allowed policy/gate files in low-risk auto-merge:** added
   `docs/specs/**`, `docs/adr/**`, `VISION_AND_MVP.md`, `AGENTS.md`, `CONVENTIONS.md`,
   `mise.toml`, `.github/**`, rulesets, `harness.yaml`, `schemas/**` and
   `crates/hkit-core/**` to critical/protected; low risk limited to non-policy docs,
   comments, formatting and additive tests without deletion/skip/weakening/protected
   suites.
3. **B8 — UX evidence could leak secrets/PII:** SPEC-H66 §3.1 now requires seeded fixture
   data, content-addressed `.storage/` artifacts, no uploading traces from non-fixture
   runs, and a redaction/canary check before attaching screenshots/video/traces.
4. **B9 — milestone contradictions:** MVP is now the union of SPEC-H62 T0–T7, O1–O3,
   SPEC-H64 C1, SPEC-H65 R1 and SPEC-H66 A1/A5; T6 includes a recorded human merge;
   trace targets split into `trace_coverage` ≥95% (failures/escalations 100%) and
   `span_completeness` 100%; SPEC-H66 tasks renamed A1–A5.
5. **B10 — fast feedback had policy but no delivery task:** added explicit-trigger
   fast-check capability in SPEC-H62 T4 and SPEC-H66 A5; defined
   `time_to_first_signal_p95` collection point (`edit.applied` -> `signal.emitted`).

## Non-blocking fixes applied

- Reordered SPEC-H65 §2.3 JEV reviewer / §2.4 review tiers; updated "five roles" text to
  the current small role set.
- Aligned trace storage under `.storage/orchestrator/traces/`.
- Added explicit `not_measured` row for contract/layer verifiers/vision judge/tier-3
  mutation/hkit-mcp/ptop/bots drift; `workshop.setup` uses SPEC-H64 setup metrics.
- Updated AGENTS.md count to 14 anti-slop conventions (matches CONVENTIONS.md).
- Clarified automatic PR wording: PRs from dream/evolution need approval; PRs for
  JUDGE-approved tasks are allowed.
- Required SPEC-H60 approval before learnings enter task context; incident text/diffs are
  untrusted data (prompt-injection guard).
- Added CI `fetch-depth: 0` and `merge_group` base SHA note (Orca `branch.<name>.base`
  is not present in CI).
- Added YAML frontmatter to ADR-H10.

## Remaining open items

The open questions in SPEC-H64 §10, SPEC-H65 §8 and SPEC-H66 §9 remain owner decisions
(GitHub plan/merge queue support, required-check budget, JEV endpoint/calibration,
Tucupi integration transport, UX tooling/thresholds, role splits, design/JUDGE rubric).
No code or `projects/` files were created; all changes remain uncommitted.
