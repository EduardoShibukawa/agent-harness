---
type: Spec
id: SPEC-H65
title: "Risk-Tiered Review with JEV, Specialized Elixir Agents and Documentation Role"
description: "Defines PR risk classification (critical/high/medium/low) using deterministic rules plus the existing JEV/System-2 judge cascade, risk-tiered review, specialized Elixir agents by lifecycle stage with scoped tools and evals, and the ADLC documentation role with a separate Tucupi engine boundary."
rag_index: false
tags: [spec, risk, jev, review, elixir, agents, otp, documentation, tucupi, okf, adlc]
related:
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H60-project-evolution-loop.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/best-practices/elixir.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H07, ADR-H08, ADR-H09, ADR-H10, ADR-H11, ADR-H12]
status: active
delivery: implemented-unverified
delivery_note: "T08 metrics unclear"
acs:
  AC-1: "PR risk classification defines critical/high/medium/low with a deterministic floor from paths, protected areas, change kind, diff bounds and contracts; JEV/System-2 may raise but never lower it; unknown is high; owner override is recorded."
  AC-2: "JEV risk triage reuses the existing SPEC-H01 hkit-judge cascade (JEV System-1 -> System-2 G0/G1/G2), with confidence threshold, risk paths, offline fail-closed behavior, base-commit config loading and calibration labels/metrics."
  AC-3: "Review depth, independence and evidence requirements are defined per risk class; reviewer is never the implementer; findings must be concrete and actionable; review metrics are recorded."
  AC-4: "Specialized Elixir agents are catalogued by lifecycle stage with inputs, allowed capabilities, context/tools, deterministic checks, outputs, forbidden actions and eval tasks; start with a small role set and split only when measured."
  AC-5: "Elixir agent design uses the researched tooling and limits: Elixir 1.20 type inference/warnings-as-errors, ExUnit/doctests, optional Dialyzer, ElixirLS MCP code intelligence, privileged Tidewave-style runtime introspection, no untrusted eval in the main BEAM, and T7 evals per model x profile x role."
  AC-6: "A documentation role is part of the ADLC: it decides and updates task-scoped docs in the same PR, checks links/frontmatter/INDEX/staleness and reports drift; docs-only changes are low risk."
  AC-7: "Tucupi remains a separate knowledge-compiler engine (facts graph, OKF v0.3 bundle, drift, MCP/llms.txt); the workshop consumes it through CLI/MCP when available and never reimplements its extractor/graph/drift or creates a second source of truth."
  AC-8: "Metrics for risk classification, review, specialized agents, documentation and drift are defined with targets/guardrails and fold into SPEC-H63 milestone gates; no auto-merge outside SPEC-H64 policy and the owner decision in §2.5."
  AC-9: "The design agent follows the intent-first gate (ADR-H12): intent contract understood first, then design, FR/NFR, stack, milestones and draft task breakdown, all open questions answered, testable ACs with recipes per SPEC-H66, and JUDGE PASS before tasks are materialized or dispatched."
---

# SPEC-H65 — Risk-Tiered Review, Specialized Elixir Agents and Documentation Role

> **Status:** Accepted for MVP scope (2026-12-16, round 4). Companion to
> [ADR-H11](../../../adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md),
> [SPEC-H64](SPEC-H64-ci-cd-auto-merge-and-setup.md) and
> [SPEC-H63](../../hkit/specs/SPEC-H63-observability-traces-and-metrics.md).

## 1. Context and evidence

- The owner wants JEV (or a similar model already available in opencode) used in the
  harness/CI/CD, for example to classify a PR as critical/high/medium/low, with different
  verification, review and auto-merge configurations; and wants Elixir-stage agents as
  specialized as practical.
- The repo already has the E1 [SPEC-H01](../../data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md)
  cascade: deterministic `$0` PR scorecard, JEV System-1 (`Noul`/`Choice`/`Score`,
  ~150 ms claimed), confidence threshold and System-2 cross-model `G0/G1/G2` validator,
  risk paths, offline `skip`/`escalate`, base-commit config loading and `advisory`/
  `blocking` enforcement. It must be reused rather than duplicated.
- Evidence on Elixir agents is positive but uneven: Elixir 1.20 gives gradual type
  inference and fast `mix compile --warnings-as-errors`; ElixirLS MCP provides
  `find_definition`, `get_docs`, `get_type_info`, `find_implementations` and dependency
  help; Tidewave provides runtime introspection (`project_eval`, SQL, logs, docs pinned
  to `mix.lock`). Counter-evidence: AutoCodeBench tasks are mostly translated pure
  functions, not OTP; Gauntlet reports cold OTP/framework generation is weaker and
  repair loops help; framework-specific private APIs need targeted context/tooling.
  Sources: [elixir-and-llm-coding](../../../reports/2026-12-16-elixir-and-llm-coding.md) and
  [best-practices/elixir.md](../../../best-practices/elixir.md).
- Documentation engine evidence: Tucupi (`/Users/shibuka/Projetos/tucupi`) is a
  local-first knowledge compiler: typed facts with provenance (`facts.jsonl` v1),
  semantic graph (`implements_rule`, `drift`), OKF v0.3 Markdown bundle with Diátaxis/
  C4/arc42/SRE audiences, `llms.txt` and MCP, and drift detection. It is a separate tool
  (Rust extractor + Python compiler, server later); it is not the workshop runtime.

## 2. Risk classification contract

### 2.1 Deterministic floor

Classify from changed paths, protected areas, change kind, diff bounds and
contract/schema impact. The floor is computed without a model. Table mirrors
[SPEC-H64 §2](SPEC-H64-ci-cd-auto-merge-and-setup.md); conflicts resolve to the higher
class.

| Class | Floor triggers (non-exhaustive) | Review / autonomy |
|---|---|---|
| **critical** | Secrets/auth/payments, deletes/migrations, release/deploy, CI workflows/rulesets, `harness.yaml`, `schemas/**`, `crates/hkit-core/**`, guardrails, protected paths, the channel trust boundary (`projects/orchestrator/priv/channel/**`, `projects/orchestrator/lib/workshop/channel/**`, `**/launchd/**`, `**/*.plist`), policy/gate docs (`docs/specs/**`, `docs/apps/*/specs/**`, `docs/adr/**`, `VISION_AND_MVP.md`, `AGENTS.md`, `CONVENTIONS.md`), `mise.toml`, irreversible actions | System-2 + independent human + owner; L1; no auto-merge, except Claude-opened PRs under §2.5 |
| **high** | Core runtime, public API/contracts, cross-slice, new dependency, large diff, risk paths, behavior config | Independent reviewer (different family when practical) + human; L1 in MVP, L2 in V1; no auto-merge, except Claude-opened PRs under §2.5 |
| **medium** | Normal slice code/refactor/tests without high triggers | Independent reviewer (System-2/fresh agent) + human sampling; L2; auto-merge only in V2 after evidence, except Claude-opened PRs under §2.5 |
| **low** | Non-policy docs (README, reports, best-practices), comments, formatting, generated docs; additive tests only when they do not delete/skip/weaken tests or touch protected suites | Lightweight fresh-agent review + human sampling; L3 eligible in V1 only after W2 + owner approval; Claude-opened PRs under §2.5 |

Unknown or missing classification raises to `high`; an owner override is a recorded
decision event with reason and actor. Protected/policy docs, schemas, CI/rulesets, `mise.toml`, guardrails and the channel trust boundary (owner-reviewed job registry, channel host/authorisation/tokens, and its launchd user agent) are `critical`, never low risk. Deleted/skipped/weakened tests fail the PR contract. The class is an input, never an excuse to skip a required deterministic check.

### 2.2 JEV/System-2 cascade (reuse SPEC-H01)

- **System-1 (JEV):** cheap calibrated triage on a bounded, redacted state (task brief,
  diff, receipt summary). Questions can include `risk_class` (`choice`: low/medium/high/
  critical), `scope_matches_spec`, `claim_matches_diff`, `anti_slop_risk` and
  `review_depth`. JEV returns calibrated confidence per question.
- **Escalate to System-2 (G0/G1/G2)** when confidence `< τ` (default 0.85), risk paths
  are touched, `anti_slop_risk` flags, the diff exceeds bounds, class disagreement occurs,
  or JEV is offline with `on_offline: escalate`. System-2 uses a distinct model family
  when practical and returns `ValidationVerdict` per
  [validator_rubric.md](../../../../templates/validator_rubric.md).
- **Raise-only:** model output may move a PR up a class but never below the deterministic
  floor. If the model and floor disagree downward, the floor wins and the event records
  the disagreement for calibration.
- **Fail-closed:** invalid/offline judge with `escalate` goes to human review; `skip`
  keeps the deterministic class and never claims model coverage. No model call in
  `hkit hook`/`verify`/`crates/hkit-core`; network stays at the CLI boundary.
- **Tamper resistance:** load config and run `hkit-judge` from the base worktree
  (`git show <base_sha>:.hkit/judge.yaml`), as SPEC-H01 requires.
- **Contract extension (to implement later):** add optional `risk_class`/`risk_reasons`
  and review tier fields to `judge_config`/`pr_scorecard` or a companion schema; keep
  `additionalProperties: false`, validate fail-closed and store the policy version.

### 2.3 JEV as a reviewer (first pass, not sole gate)

JEV-as-a-Judge is a good fit as a cheap, calibrated **first-pass reviewer/triage** because
it matches stronger judges where the verdict can be read off the supplied text (scope
fit, intent/claim groundedness, anti-slop risk, risk class, review depth, missing
acceptance criteria), at low cost and latency. Evidence:
- [JEV-as-a-Judge: Accept When Confident, Escalate When Unsure](https://arxiv.org/html/2609.26550v6)
  reports near-generative accuracy where the verdict is readable from the text, weaker
  accuracy where the verdict must be derived (math, code, logic), ~0.15 s median and
  ~0.36% of fee, and confidence routing (accept confident, escalate rest) that matches or
  beats the strong judge at a fraction of the fee.
- [Braintrust](https://www.braintrust.dev/evals/jev-vs-gpt-eval-judges) recommends JEV as
  a lower-cost first pass for lower-risk/less-complex correctness checks and a reasoning
  model as final reviewer for complex code, math or high-risk decisions.
- [LangChain](https://www.langchain.com/blog/jev-agent-evals-langsmith),
  [MLflow](https://mlflow.org/blog/jev-llm-judge) and
  [SREGym](https://www.sregym.com/blog/jev-as-a-judge) report similar cost/latency and
  cascade gains; SREGym's cascade reached 98.7% agreement with the LLM judge at a
  quarter of the cost.

Rules: deterministic gates first; JEV answers only its calibrated question set; accept
only when confidence ≥ τ; escalate to System-2 on low confidence, risk paths, code/logic/
complexity, class disagreement or offline; JEV may raise risk class, never lower the
deterministic floor; never rely on JEV alone for critical/high risk or complex code;
confidence routing weakens on style-adversarial/reference-free prose, so include those
in calibration; re-calibrate after model/prompt changes and freeze thresholds on a
dev/held-out split before blocking.

### 2.4 Review tiers

| Class | Reviewers | Focus | Output |
|---|---|---|---|
| critical | System-2 + independent human + owner | security, data loss, rollback, CI/guardrail/policy integrity | verdict + explicit human approval + rollback proof |
| high | independent reviewer (fresh context, different family when practical) + human | spec fit, design/contracts, OTP lifecycle, tests, risk | verdict + human approval (L1 MVP, L2 V1; no auto-merge, except Claude-opened PRs under §2.5) |
| medium | independent reviewer (System-2 or fresh agent) + human sampling | spec fit, tests, scope, VSA/750L, security basics | verdict + sampling record |
| low | fresh-agent reviewer (lightweight) + human sampling | docs/tests correctness, links/frontmatter, no behavior change | short verdict + sampling record |

Reviewer never shares the implementer's session; findings must name file/line/issue
and a concrete fix. No pedantic style noise when a deterministic check already covers
it. Review metrics: findings accepted/rejected, false-positive review rate, review
turnaround, defect escape rate by class, human review load and override rate.

### 2.5 Owner decision (2026-12-22): merge of Claude-opened PRs

On 2026-12-22 the owner decided that PRs opened by Claude (routines and tasks) merge
without waiting for him when all of these hold on the PR's current head:

1. It was reviewed with the rubric ([`docs/review/RUBRIC.md`](../../../review/RUBRIC.md)),
   the review comment is on the PR for that head SHA, and its verdict is not
   `Bloqueado`.
2. It is not a draft.
3. No check fails, except a check that also fails on `main`.

PRs the owner opens get review and a comment only; he merges them.

**Why:** the owner reviews work while it moves and steers it through
[`docs/intent.md`](../../../intent.md) instead of approving each PR; the PR comment and the
copy in `docs/review/` keep the audit trail. The risk class still sets review depth and
appears in every review comment; for Claude-opened PRs it no longer blocks the merge.
This replaces "never auto-merge" for `critical`/`high` in §2.1 and §2.4 for that case
only.

**Opened by Claude** means the PR's commits are authored or co-authored by Claude and
its description carries the Claude Code mark. Every PR shows the owner's GitHub account
as author, so the account alone cannot tell them apart.

## 3. Specialized Elixir agents by lifecycle stage

Start with the small SPEC-H62 role set (planner/spec critic, implementer, verifier,
reviewer/integrator, retro/dream), then specialize by stage only when the T7 eval shows
a quality, token or review-finding benefit. Every role gets a role card: stage, inputs,
allowed capabilities, context pack, deterministic checks/tools, outputs, forbidden
actions and eval tasks.

| Stage | Agent specialization | Inputs / context | Allowed tools & deterministic checks | Outputs / forbidden |
|---|---|---|---|---|
| **0 Setup/scaffold** | Mix/scaffold agent | Repo stack, `mise`/CI config, chosen slice layout | Mix new/existing project, `mix format --check-formatted`, `mix compile --warnings-as-errors`, pin deps via `mix.lock` | minimal VSA skeleton, tasks; never invent new Mix apps/umbrella without ADR |
| **1 Intent/design** | Intent clarifier + design agent | Initial user intent (may be sparse), constraints, existing modules, typespecs, references | Code intelligence (ElixirLS MCP), docs pinned to `mix.lock`; intent contract; design + FR/NFR + stack + milestones + draft tasks + AC recipes; JUDGE gate | `intent_contract` + design packet + answers to open questions; asks human instead of guessing; no code or tasks before intent understood and JUDGE PASS (ADR-H12) |
| **2 Implement** | Elixir implementer | Task, spec, design, file pointers, recent failures | Edit/write in sandbox worktree, compile/type feedback, code intelligence, `with`/pattern matching, pure core + effects at edges | slice code + tests; no `Code.eval_string` of untrusted model text in main BEAM, no silent `rescue`, no dynamic atoms |
| **3 Test/verify** | Elixir verifier | Diff, AC, design, receipts | `mix test`, doctests, ExUnit tags, property tests (StreamData optional), failure injection, `mix compile --warnings-as-errors`, optional Dialyzer | receipts/verdicts; never accepts impl claim; no skipped/zero-test PASS |
| **4 Review** | Elixir reviewer + System-2 | Diff, spec/AC, risk class, tests, receipts | Fresh context; `G0/G1/G2` rubric; checks OTP lifecycle, supervision, error tuples, boundaries, idempotency/durability, VSA/750L, risk | `ValidationVerdict`; never same session as implementer; critical/high requires human |
| **5 Release/CI** | Release/integrator agent | Merged PR/commit, release config, migrations | `mix release`, `config/runtime.exs` (secrets from env, never in git), migration/rollback checks, health/telemetry, CI required checks | release/integration notes + rollback; no deploy/secrets action without gate; critical human approval |
| **6 Runtime/ops** | Observability/ops agent (optional later) | Telemetry/traces/logs, incidents, runtime state | Elixir telemetry/OTel spans, logs, Tidewave-style introspection as privileged read tools | diagnosis/incident notes; `project_eval` never in the sandbox by default; no secrets in spans |
| **7 Docs** | Documentation agent | Changed behavior, spec/AC, existing docs, optional Tucupi facts/pages | Update task-scoped docs; link/frontmatter/INDEX checks; ExDoc `@doc`/`@moduledoc` + doctests; query Tucupi via CLI/MCP if available | docs in same PR + stale/drift notes; never rewrites code semantics, never edits Tucupi engine, no second source of truth |
| **8 Retro/dream** | Retro/dream agent | Event log, traces, receipts, merge outcomes, incidents | Deterministic mining + proposals per SPEC-H60; shadow/A-B validation | redacted learning/guardrail/core issue draft; `--once`, no core edit/PR, no threshold self-edit |

Elixir-specific rules for all agents:
- Compiler/type feedback is the cheapest gate: Elixir 1.20 type inference, `@spec`/`@doc`,
  `mix compile --warnings-as-errors`, `mix format --check-formatted`, ExUnit/doctests.
  Dialyzer is optional extra coverage, not the first gate.
- Phases of a Mix project lifecycle are explicitly checked: scaffold/deps -> compile ->
  test -> review -> release config -> runtime observability -> docs. A stage agent may
  read other stages' outputs but may only write its owned artifacts/capabilities.
- OTP/framework behavior is eval-heavy: supervision trees, GenServer/Task timeouts,
  crash recovery, idempotency and durable writes before reply; do not rely on benchmark
  rankings. T7 eval kit measures `pass@1`, `pass@repair`, attempts, tokens, time and
  tool calls per model x profile x role; use Gauntlet core as external baseline.
- Privileged tools: `project_eval`, SQL, shell-like actions and deploy are scoped grants
  with receipts, never defaults; sandboxed code mode stays in a separate OS process
  (SPEC-H62).

## 4. Documentation role and Tucupi boundary

**Decision:** keep the documentation *engine* separate from the ADLC runtime, and make
documentation an ADLC *role*.

- **Tucupi (separate tool):** owns repo-wide knowledge compilation: deterministic fact
  extraction (code/infra/CI), semantic business rules, `implements_rule`, drift between
  code/infra/business, OKF v0.3 Markdown bundle, `llms.txt` and MCP. Its public contracts
  are `facts.jsonl` v1 and the semantic graph v1 (`contracts/README.md` in the Tucupi
  repo). It serves product, engineering, operations and agent audiences.
- **Workshop docs role (this system):** owns task-scoped documentation in the ADLC loop:
  decides which docs a change requires (spec/ADR, README, reference, runbook, changelog
  note, ExDoc), updates them in the same PR, runs documentation checks, reports stale
  docs/drift and opens follow-up tasks. It consumes Tucupi through CLI/MCP when
  available; otherwise it uses the repo's docs. It does not implement a fact extractor,
  graph or drift engine, and does not copy Tucupi's output into a conflicting source of
  truth.
- **Source of truth:** code and specs/ADRs in this repo remain authoritative for this
  repo; Tucupi pages are derived with provenance and verification status. A drift report
  is evidence for a task, not an automatic rewrite.
- **Docs checks (deterministic where possible):** markdown links, frontmatter/schema,
  `docs/INDEX.md` entry, one Diátaxis type per page, `AGENTS.md <= 80` lines, file
  `<= 750` lines, stale markers, `@doc`/doctest presence for public Elixir APIs. Docs-only
  PRs are `low` risk (within SPEC-H64 bounds) and can enter the low-risk auto-merge pilot
  after W2 + owner approval.
- **Integration timing:** optional CLI/MCP query of Tucupi is a V1/V2 integration, not a
  hard dependency of MVP; no code is imported between repos in the first slice. Open:
  whether Tucupi runs in this repo via MCP, CLI, or both, and who owns the docs taxonomy
  for agent-harness docs (pending owner decision).

## 5. Metrics and targets

All metrics are versioned in [SPEC-H63](../../hkit/specs/SPEC-H63-observability-traces-and-metrics.md)
and derived from events/receipts/evals; no self-reported success.

| Area | Metric | Formula (source) | Target / guardrail |
|---|---|---|---|
| Risk | `risk_class_accuracy` | correct class / audited PRs (audit labels) | ≥ 95% on audited sample |
| Risk | `risk_under_classification_rate` | critical/high labeled low / critical+high | **0** (fail-closed) |
| Risk | `risk_override_rate` | owner overrides / PRs | diagnostic; record reason |
| JEV cascade | `jev_confidence_vs_agreement` / `system2_escalation_rate` | JEV confidence vs System-2/human verdict; escalations / judged PRs | calibrate before `blocking`; no blocking before agreement measured |
| JEV cost | `judge_latency_ms` / `judge_cost_per_pr` | per cascade call | bounded time/cost; offline never blocks deterministic gates |
| Review | `review_finding_precision` / `false_positive_review_rate` | accepted findings / findings; rejected / findings | actionable findings only; pedantic noise audited down |
| Review | `review_turnaround_p95` / `defect_escape_rate_by_class` | review create to decision; escaped defects by class | owner-tunable; compare human baseline |
| Specialized agents | `role_pass_at_1` / `role_pass_at_repair` / `role_tokens_per_verified_task` | T7 eval per model x profile x role | no role promotion/split without measured benefit |
| Agents | `role_review_acceptance` / `role_tool_errors` | reviewer acceptance; tool/compile errors per attempt | split roles only when quality/tokens justify |
| Docs | `docs_coverage_changed_behavior` | changed user/public behavior with updated docs / changed behavior | 100% for public/contract changes |
| Docs | `docs_link_frontmatter_pass` / `stale_docs_count` / `docs_freshness_lag` | docs checks; stale markers; code change to doc update time | pass 100%; stale tracked with owner |
| Docs/Drift | `open_drift_by_severity` / `docs_review_acceptance` | Tucupi drift reports when connected; docs review outcome | no unreviewed high drift silently closed |
| CI/auto-merge | see [SPEC-H64 §7](SPEC-H64-ci-cd-auto-merge-and-setup.md) | CI/queue/auto-merge/post-merge metrics | low-risk pilot only after W2 + owner approval |
| Fast loop | `time_to_first_signal_p95` / `watch_reload_noise_rate` | edit to compile/type/lint/test signal; spurious reload/error events (events) | fast, trustworthy signal; stale/hot-reload output is not acceptance evidence |

Milestone mapping: MVP includes deterministic risk floor (advisory) and docs checks;
V1 includes calibrated JEV/System-2 risk triage, specialized role cards/evals and docs
role; V2/Vn includes role splits/promotions, medium auto-merge eligibility and optional
Tucupi integration, each with hypothesis/baseline/target/guardrail.

## 6. First-slice work (after design validation)

1. **R1 risk floor:** deterministic classifier + tests for protected paths, diff bounds
   and unknown -> high; emit `risk_class` event; wire into `workshop-gate` (SPEC-H64 C2).
2. **R2 JEV adapter:** extend `hkit-judge`/`judge_config`/`pr_scorecard` for optional
   risk fields reusing the existing cascade; tests for raise-only, offline, base-commit
   config and disagreement logging.
3. **R3 role cards:** define the minimal role cards for intent/design/implement/verify/
   review/docs/retro; add T7 eval tasks per Elixir stage; no new agents until eval shows
   a need. Design agent must emit `intent_contract`, design packet, FR/NFR, stack,
   milestones, draft tasks, AC recipes and open-question answers; JUDGE gate before task
   materialization.
4. **R4 docs role:** docs checklist/checks in `workshop-gate`; docs role card; optional
   Tucupi query spike documented but not required for MVP.

## 7. Acceptance Criteria

- **AC-1:** Risk classes with deterministic floor; JEV/System-2 raise-only; unknown high;
  owner overrides recorded; class maps to verification/review/autonomy.
- **AC-2:** JEV risk triage reuses SPEC-H01 cascade with confidence threshold, risk
  paths, offline fail-closed, base-commit config and calibration labels/metrics.
- **AC-3:** Review depth/independence/evidence defined per class; reviewer != implementer;
  concrete findings; review metrics recorded.
- **AC-4:** Elixir agents catalogued by stage with inputs, capabilities, context/tools,
  checks, outputs, forbidden actions and eval tasks; start small, split by measured need.
- **AC-5:** Elixir design uses researched tooling/limits (types/warnings-as-errors,
  ExUnit/doctests, optional Dialyzer, ElixirLS MCP, privileged runtime introspection, no
  untrusted eval in main BEAM, T7 evals).
- **AC-6:** Docs role in ADLC updates task-scoped docs, checks links/frontmatter/INDEX/
  staleness, reports drift; docs-only changes low risk.
- **AC-7:** Tucupi stays separate engine; workshop consumes via CLI/MCP when available;
  no reimplementation or second source of truth.
- **AC-8:** Metrics/targets/guardrails defined and mapped to SPEC-H63 milestones; no
  auto-merge outside SPEC-H64 policy.
- **AC-9:** Intent-first design gate (ADR-H12): intent contract understood before design;
  design agent produces design, FR/NFR, stack, milestones, draft tasks, AC recipes
  (SPEC-H66) and answers to open questions; JUDGE PASS before tasks are materialized.

## 8. Open questions

> **Resolved 2026-12-16 (round 4):** questions 1-6 below — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

1. Which JEV endpoint/model is available in opencode today (local/remote), and what is
   its latency/cost/label calibration? Should JEV run in advisory mode for ≥ 20 PRs before
   `blocking`, as SPEC-H01 requires?
2. Should risk classification live inside `judge_config`/`pr_scorecard` or a companion
   schema? Who owns the deterministic floor list and protected-path patterns?
3. Which Elixir roles are actually distinct agents vs profiles/skills of one role in the
   first slice? Proposed: keep SPEC-H62's small role set (intent clarifier/design,
   implementer, verifier, reviewer/integrator, docs, retro) and add stage-specific role
   cards until T7 eval justifies splitting.
4. Dialyzer in CI: how expensive is it on the workshop codebase, and is it advisory or
   required later? Tidewave `project_eval` access policy in dev vs agent runtime?
5. Tucupi integration: CLI, MCP or both; which repo/branch; does agent-harness adopt OKF
   frontmatter more broadly or keep current frontmatter? Who owns docs taxonomy and
   verification status?
6. How to link follow-up fixes/reverts to the original intent for `regret_free_merge_rate`
   and docs drift (PR labels, commit trailers, Tucupi IDs)?
