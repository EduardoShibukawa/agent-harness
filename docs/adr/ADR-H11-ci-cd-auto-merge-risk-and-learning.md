---
type: ADR
id: ADR-H11
title: "CI/CD, Auto-Merge, Risk-Tiered Review and Post-Merge Learning"
description: "Chooses GitHub PR/merge-queue enforcement, risk-classified verification and review with JEV/System-2 triage, evidence-gated low-risk auto-merge, post-merge learning from failures, and an agent-run setup capability."
rag_index: false
tags: [adr, ci-cd, auto-merge, risk-classification, jev, review, learning, setup, adlc]
related:
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/reports/2026-12-16-web-research-addendum.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-22T00:00:00Z
status: Accepted
deciders: [owner]
---

# ADR-H11 — CI/CD, Auto-Merge, Risk-Tiered Review and Post-Merge Learning

> **Status:** Accepted (2026-12-16, round 4). No implementation yet; details are in
> [SPEC-H64](../apps/workshop/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md) and
> [SPEC-H65](../apps/workshop/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md).
> **Partly superseded (2026-12-22):** for PRs opened by Claude, the auto-merge eligibility
> in decision 3 is replaced by [ADR-H13](ADR-H13-claude-opened-prs-merge-after-rubric-review.md)
> (merge after the rubric review, at any risk class). The rest of this ADR stands.

## Context

1. The owner wants PR-based delivery with auto-merge to make agents' work easier, while
   keeping failures fixable and turning them into learning for later sessions.
2. The repo has no `.github/workflows` yet. Deterministic gates exist in `hkit verify`,
   `harness.yaml`/`mise`, and the opt-in `hkit-judge` E1 cascade (`SPEC-H01`):
   deterministic PR scorecard, JEV System-1 (`Noul`/`Choice`/`Score`) and System-2
   cross-model validator. `judge_cascade.py` already has risk paths, confidence
   escalation, base-commit config loading and `advisory`/`blocking` enforcement.
3. Talks and field reports say do not automate a bad loop: Lauren Tan's factory
   auto-merges only after the inner loop is constrained by framework, lints and
   verification [1]; Factory's autonomy is earned through measured outcomes such as
   regret-free merge rate [2]. GitHub auto-merge and merge queues enforce the base
   branch's required checks, so the policy is only as strong as the required gates [3].
4. The owner also asked for four risk classes (critical/high/medium/low) with different
   verification, review and auto-merge rules; for specialized Elixir agents per stage;
   and whether documentation should be a separate tool or part of this system. Tucupi
   (separate local-first knowledge compiler, OKF v0.3, facts graph, drift and MCP/llms.txt)
   is the reference for the documentation engine; its contracts and vision docs were
   reviewed on 2026-12-16.

## Decision

1. **CI/CD is the enforcement layer for landing.** GitHub PRs are the landing unit.
   Required checks run on `pull_request` and `merge_group` (GitHub merge queue when
   available; otherwise `Require branches to be up to date before merging`). Required
   checks come from `harness.yaml`/`mise` (including `bun` for adapters/catalogs/
   fixtures/scripts) plus `hkit verify --diff --ratchet --layer all`, contract/AC
   traceability, secret/redaction checks and the PR contract. Agents never bypass branch
   protection; owner bypass is recorded. CI config, rulesets/workflows, policy/gate docs
   (`docs/specs/**`, `docs/adr/**`, `AGENTS.md`, `CONVENTIONS.md`, `VISION_AND_MVP.md`),
   schemas, `mise.toml`, `crates/hkit-core/**` and other protected paths are critical
   changes and cannot be auto-merged.
2. **Risk classification uses a deterministic floor, with JEV/System-2 only raising it.**
   Every PR gets a class: `critical`, `high`, `medium` or `low`. Paths, protected areas,
   change type, diff bounds and contracts set a deterministic minimum. The existing
   E1 `hkit-judge` cascade may review/triage ambiguous cases (JEV System-1 as a cheap
   calibrated first pass, System-2 G0/G1/G2 on low confidence, complex code/logic, risk
   paths or class disagreement); JEV is a reviewer first pass, never the sole gate for
   high/critical risk. It may raise the class but never lower it below the deterministic
   floor. Unknown or unclassified work is `high`. The owner can override any class with a
   recorded decision event. The class selects verification depth, review depth, autonomy
   level and auto-merge eligibility.
3. **Auto-merge is policy-gated, not the default.** *(Superseded for Claude-opened PRs by
   [ADR-H13](ADR-H13-claude-opened-prs-merge-after-rubric-review.md), 2026-12-22.)* MVP/W1 has no auto-merge (human
   merge). V1 implements the policy engine, merge queue and post-merge loop; after the
   W2 supervised baseline targets are met and the owner explicitly enables it, auto-merge
   applies only to pre-approved `low`-risk changes at L3 (non-policy docs, additive
   tests, formatting; never policy/gate files). `medium` may become eligible in V2 after
   measured evidence; `high` and `critical` are never auto-merged. A kill switch,
   rate limits, 100% metadata trace/receipts and ≥10% human audit of low-risk auto-merges
   are mandatory.
4. **Every merge produces an outcome and a learning path.** The workshop records
   `merge_outcome` with PR, merge SHA/tree, trace, intent/spec/task, risk class, checks
   and human/auto decision. It watches main checks, reverts and follow-up fixes (14-day
   window). Failures trigger revert-first or fix-forward policy, root-cause
   classification, a regression test/eval case, and a guardrail/skill/config proposal via
   `SPEC-H60` with provenance. Learnings feed the next session's context; thresholds,
   core code and CI/guardrail rules are never silently changed.
5. **The agent can set up CI/CD for the owner, with confirmation.** A `workshop.setup`
   capability/skill inspects the repo, produces a dry-run plan (workflow, required checks,
   rulesets/branch protection, labels, CODEOWNERS, auto-merge policy disabled by default,
   merge queue or fallback, hkit config, docs role), asks the owner to confirm, applies
   idempotently through `gh`/GitHub API with least privilege, verifies every setting,
   records a receipt/event and gives rollback steps. The agent never enables auto-merge
   or bypasses rules without explicit owner confirmation. Local-only mode works without
   GitHub.
6. **Documentation has a role in the ADLC, not a duplicated engine.** Tucupi stays a
   separate knowledge-compiler tool (facts graph, OKF v0.3 bundle, drift, MCP/llms.txt).
   The workshop adds a `docs` role that owns task-scoped documentation in the same PR
   (ADR/spec/README/reference/runbook), checks links/frontmatter/INDEX/staleness and
   consumes Tucupi through CLI/MCP when available. The docs role never reimplements
   Tucupi's extractor/graph/drift and never invents a second source of truth.
7. **Specialized Elixir agents are introduced incrementally by measured need.** The role
   catalog covers Elixir stages (setup/scaffold, domain/design, implement, test/verify,
   review, release/CI, runtime/observability, docs, retro/dream) with scoped tools,
   context and evals. Start with the SPEC-H62 roles; split into more specialized agents
   only when eval or audit shows a quality/token benefit. All code remains vertical
   slices (ADR-H09); every baseline reuses `hkit` deterministic checks and receipts.

## Consequences

- Positive: PR review load moves to risk-appropriate levels; low-risk changes can land
  automatically with evidence; errors become regression tests/eval cases/guardrails
  instead of recurring; setup is reproducible and reviewable; docs stay connected to the
  code and to Tucupi without merging the two products.
- Negative/risks: auto-merge can amplify a weak check or misclassified risk; JEV may be
  uncalibrated or offline; CI minutes and merge-queue latency increase; drift between
  repo docs, Tucupi bundle and session context; agent-run setup may need GitHub plan
  features (merge queue/rulesets) that are unavailable, so fallback must be explicit.
- Mitigations: deterministic floor plus raise-only JEV; fail-closed unknown -> high;
  required checks on merge group; protected paths for CI/config; zero secrets; sampling
  audits; kill switch; W2/W3/W4 promotion gates; setup dry-run and owner confirmation.

## Alternatives rejected

- **Auto-merge on by default from day one:** no measured inner loop; violates
  SPEC-H61/62 and the "do not automate a bad loop" evidence.
- **JEV/LLM as the sole risk or merge gate:** non-deterministic, can be gamed/misled,
  offline breaks; rejected in favor of deterministic floor + fresh-context review.
- **Reimplement documentation generation inside the workshop:** duplicates Tucupi's
  facts graph/OKF/drift; rejected in favor of a docs role plus an optional contract.
- **Many specialized Elixir agents upfront:** more prompts, tokens and coordination
  before evals justify them; rejected in favor of a incremental catalog.

## References

- [1] [All Code Is Slop (Except Mine)](https://ai.engineer/talks/O_zcc6Xl12g-all-code-is-slop-except-mine),
  notes in [2026-12-16-lauren-tan-reference.md](../reports/2026-12-16-lauren-tan-reference.md).
- [2] [Earning Autonomy](https://ai.engineer/talks/PEkRWqhBbl4-earning-autonomy-from-missions-workstreams).
- [3] GitHub Docs: [auto-merge](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/automatically-merging-a-pull-request),
  [merge queue](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/configuring-pull-request-merges/managing-a-merge-queue),
  [rulesets](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-rulesets/available-rules-for-rulesets).
- [4] [Observability and metrics research](../reports/2026-12-16-observability-and-metrics-research.md).
- [5] [Elixir and LLM coding](../reports/2026-12-16-elixir-and-llm-coding.md),
  [Elixir stages and docs boundary](../reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md).
- [6] Tucupi reference (separate repo): `/Users/shibuka/Projetos/tucupi` —
  `docs/research/01-pesquisa-e-decisao-arquitetural.md` and `contracts/README.md`.
