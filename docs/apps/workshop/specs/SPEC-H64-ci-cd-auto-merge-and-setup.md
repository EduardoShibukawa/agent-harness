---
type: Spec
id: SPEC-H64
title: "CI/CD, Auto-Merge, Post-Merge Learning and Agent Setup"
description: "Defines the PR/CI/CD pipeline with mise and bun, risk-tiered required checks and review, evidence-gated low-risk auto-merge with merge queue, post-merge observation and learning, and an agent-run setup capability with owner confirmation."
rag_index: false
tags: [spec, ci-cd, auto-merge, merge-queue, risk, jev, review, learning, setup, mise, bun, adlc]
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
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-22T00:00:00Z
horizon: V2
adrs: [ADR-H07, ADR-H08, ADR-H09, ADR-H10, ADR-H11]
status: active
delivery: partial
delivery_note: "auto-merge gates T05-T07 missing"
acs:
  AC-1: "CI/CD runs deterministic required checks on pull_request and merge_group from harness.yaml/mise, including hkit verify, stack tests, contract/AC traceability, secret/redaction and PR contract checks; agents cannot bypass branch protection; protected paths are critical."
  AC-2: "Every PR receives a risk class (critical/high/medium/low) from a deterministic floor; JEV/System-2 may raise but never lower it; unknown is high; owner overrides are recorded; class selects verification, review, autonomy and auto-merge eligibility."
  AC-3: "Auto-merge is off in MVP; V1 implements the policy and enables low-risk L3 only after W2 targets and explicit owner approval; high/critical never auto-merge; merge queue or up-to-date recheck validates the merged tree; kill switch, rate limits and sampling audits exist. Claude-opened PRs follow ADR-H13 (§4.0)."
  AC-4: "Every merge records merge_outcome with PR, merge SHA/tree, trace, intent/spec/task, risk class, checks and decision; main checks, reverts and follow-up fixes are observed for 14 days."
  AC-5: "Failures trigger revert-first or fix-forward policy, root-cause classification, a regression test/eval case and a SPEC-H60 learning proposal with provenance; learnings enter the next session context; thresholds/core/CI rules are never silently changed."
  AC-6: "An agent-run workshop.setup capability/skill inspects the repo, produces a dry-run plan, requires owner confirmation, applies idempotently via gh/GitHub API with least privilege, verifies settings, records a receipt and provides rollback; auto-merge stays disabled by default."
  AC-7: "The stack includes mise and bun: CI installs pinned tools via mise and runs mise tasks; bun covers adapters, catalogs, fixtures and TS scripts; no shell scripts or inline shell steps are added to mise tasks."
  AC-8: "CI/CD, risk and post-merge metrics are defined with targets and guardrails and feed SPEC-H63 milestone gates; first-slice work is specified without enabling auto-merge in MVP."
---

# SPEC-H64 — CI/CD, Auto-Merge, Post-Merge Learning and Agent Setup

> **Status:** Accepted for MVP scope (2026-12-16, round 4). Companion to
> [ADR-H11](../../../adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md) (Proposed),
> [SPEC-H65](SPEC-H65-risk-review-specialized-agents-and-docs.md) and
> [SPEC-H63](../../hkit/specs/SPEC-H63-observability-traces-and-metrics.md).

## 1. Principles

1. **The PR is the landing unit; CI is the enforcement layer.** Agent claims are not
   evidence. Required checks, receipts bound to the commit/tree and independent review
   decide whether a change can land.
2. **Risk selects the path.** Critical/high/medium/low changes get different verification,
   review and autonomy rules. The deterministic floor is authoritative; JEV/System-2 can
   only raise the class.
3. **Auto-merge is earned, narrow and reversible.** It is off in MVP, enabled only for
   pre-approved low-risk changes after measured evidence and owner approval, and can be
   stopped by a kill switch.
4. **Every failure becomes a learning with provenance.** A post-merge failure produces
   an incident, a regression test/eval case and a proposal; it never silently edits
   thresholds, core code or CI rules.
5. **Setup is reproducible and owner-confirmed.** The agent can do the setup work, but
   repo settings and auto-merge enablement need explicit owner confirmation.
6. **Use the repo's real stack.** `mise` is the task/toolchain entry point and `bun` is
   the JS/TS runtime for adapters, catalogs, fixtures and scripts (`mise.toml` pins
   Python, uv, Node and bun; Elixir/Erlang are added by the workshop slice). Task bodies
   stay direct commands, not shell scripts or inline shell steps.

## 2. Risk classes and tiered policy

Deterministic rules set the minimum class from changed paths, protected areas, change
kind, diff bounds and contract/schema impact. JEV/System-2 classification is specified in
[SPEC-H65](SPEC-H65-risk-review-specialized-agents-and-docs.md) and reuses
[SPEC-H01](../../data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md); it may raise the class, never
lower the floor. Unknown or missing classification is `high`.

| Class | Deterministic examples (floor) | Verification | Review | Autonomy / auto-merge |
|---|---|---|---|---|
| **critical** | Secrets/auth/payments, data deletion or migration, release/deploy, CI workflows/rulesets, `harness.yaml`, `schemas/**`, `crates/hkit-core/**`, guardrails, protected paths, policy/gate docs (`docs/specs/**`, `docs/adr/**`, `VISION_AND_MVP.md`, `AGENTS.md`, `CONVENTIONS.md`), `mise.toml`, irreversible actions | Full `hkit verify --diff --ratchet --layer all`, stack tests, contract/AC, secret scan; security/property/eval where relevant | Independent System-2 + human owner + independent human reviewer; fresh context | L1; **never auto-merge**; owner approval recorded |
| **high** | Core runtime, public API/contracts, cross-slice changes, new dependency, large diff, risk paths, config affecting behavior | Full deterministic checks + targeted extra checks (contract, migration, eval) | Independent reviewer (different family when practical) + human approval | L1 in MVP, L2 in V1 with human approval; **never auto-merge** |
| **medium** | Normal feature/bugfix slice without high-risk triggers, internal refactor, tests with runtime impact | Deterministic checks + independent reviewer (System-2 or fresh agent) | Independent review; human sampling | L2 human merge in V1; auto-merge candidate only in V2 after measured evidence |
| **low** | Non-policy docs (README, reports, best-practices), comments, formatting, generated docs; additive tests only when they do not delete/skip/weaken tests or touch protected suites | Deterministic checks + docs/link/frontmatter checks when relevant | Lightweight independent review (fresh agent); human sampling | L3 auto-merge eligible in V1 **only** after W2 targets + owner approval |

Starting diff bounds (owner-tunable, recorded): low-risk auto-merge candidate ≤ 200 changed
lines and ≤ 5 files; docs-only ≤ 400 lines and ≤ 10 files; anything above is raised to
`medium`/`high`. Any change to `.github/workflows/**`, rulesets, `harness.yaml`,
`schemas/**`, `crates/hkit-core/**`, `mise.toml`, `AGENTS.md`, `CONVENTIONS.md`,
`VISION_AND_MVP.md`, `docs/specs/**`, `docs/apps/*/specs/**` or `docs/adr/**` is
`critical` and never auto-merges under §4.1 (Claude-opened PRs follow §4.0). Deleted, skipped or weakened tests fail the PR contract; tests-only is not
low risk when it changes test policy, fixtures or coverage gates.

## 3. CI/CD pipeline

### 3.1 Stages

1. **Local (pre-commit / stop hook):** `hkit hook`, `hkit verify --diff --ratchet` and
   stack commands; fast feedback only, never the sole gate.
2. **PR CI (required):** triggered on `pull_request`; installs pinned tools via `mise`
   (including `bun`), runs:
   - `mise run lint` (Rust fmt/clippy) and stack format/lint/type checks;
   - `mise run test-all` (Rust, harness, data-ml, catalogs, adapters via bun) or the
     path-scoped equivalent from `harness.yaml`/`mise` when the full suite is too slow;
   - `mise run hkit:verify` (`hkit verify --diff --ratchet --layer all --repo .`);
   - contract/AC traceability (intent/spec/task/AC linked in PR contract);
   - secret/PII scan and redaction canary;
   - receipt check bound to PR head SHA/tree hash, not a stale or self-reported receipt;
   - docs checks when docs change (links, frontmatter, INDEX, stale markers);
   - risk classification and review gate (`workshop-gate` status).
3. **Merge queue (required where available):** workflow triggers on `merge_group` too;
   required checks run on the merge group tree. If the repo/plan does not support merge
   queue, enable "Require branches to be up to date before merging" and re-run required
   checks after base updates; auto-merge waits for them. Never merge on a stale PR head.
4. **Post-merge:** verify main, run smoke/eval checks, record `merge_outcome` and watch
   for reverts/follow-up fixes (section 5).
5. **Advisory/nightly (not required per PR):** mutation, full eval suite, property/fuzz,
   dream/retro, dependency audit. Advisory results never silently replace required gates.

### 3.2 Required checks and branch protection

- Required checks are deterministic, reproducible and fail-closed; flaky checks are fixed
  or quarantined with an owner and expiry, never silently marked optional.
- `workshop-gate` is a required status produced by the CI/workshop gate. It validates
  the PR contract, risk class, required checks, receipt binding, review receipt and
  auto-merge eligibility. It is not a substitute for stack tests.
- Branch protection/rulesets require PRs, required checks, linear/squash history and
  no force-push/delete on the protected branch. Agents have no bypass. Owner bypass is
  an audited event with reason.
- CI tokens are least-privilege and read-only by default; secrets are never exposed to
  fork PRs or agent logs; actions are pinned by commit SHA; workflow changes are
  `critical` and require human approval.
- The repo has no `.github/workflows` today; adding it is part of the setup slice
  (section 6), not an implicit change.

### 3.3 Toolchain: mise and bun

- `mise.toml` is the single task/toolchain entry point: `mise run test-all`, `lint`,
  `ci-gate`, `judge`, `hkit:verify`, `hkit:doctor` and the Elixir tasks added by the
  workshop slice. CI installs the pinned tool versions through `mise` (for example
  `jdx/mise-action` or `mise install`) and calls `mise run ...`; it does not duplicate
  commands in YAML.
- `bun` is the JS/TS runtime for `adapters/`, `harness/agent-catalogs/`,
  `fixtures/kinetix/` and `scripts/*.ts` (for example `scripts/start_otelcol.ts`).
  `harness.yaml` path rules and `mise` tasks stay the source of truth for bun checks.
- Task bodies remain direct commands; no shell scripts or inline shell steps are added
  to `mise.toml` (existing convention). New tasks are added only when a real gate or
  workflow needs them.

## 4. Auto-merge contract

### 4.0 Claude-opened PRs (ADR-H13, 2026-12-22)

For PRs opened by Claude (routines and tasks), the owner's rule in
[ADR-H13](../../../adr/ADR-H13-claude-opened-prs-merge-after-rubric-review.md) and
[`docs/intent.md`](../../../intent.md) applies instead of §4.1: merge at any risk class once
the PR was reviewed with the rubric (verdict not `Bloqueado`), is not a draft and has no
failing check that does not also fail on `main`, and only while `docs/intent.md` says
`pause: false`. The owner stops it with `pause: true` or narrows it by editing the intent. PRs the owner opens get review and a comment only. §4.1 and §4.2 remain the
design for the Workshop's own merge pipeline.

### 4.1 Eligibility (all must hold)

- risk class is `low` (V1 pilot) and the owner policy enables low-risk auto-merge;
- autonomy level is L3 for the task/workstream and the inner loop has met W2 targets;
- PR links intent/spec/task/AC and has the complete PR contract (what/why/risk/rollback/
  evidence/review question);
- all required checks are `success` on the PR head and on the merge group; no pending,
  skipped-unexpected or neutral required check;
- valid PASS receipt bound to the PR head tree and re-verified on the merge group;
- independent reviewer receipt (fresh context; not the implementer) and no open
  blocking review comments;
- no protected path, no secret/PII finding, no open escalation, no `do-not-merge` label,
  not a draft, diff within bounds;
- rate limit not exceeded and kill switch is off.

### 4.2 Mechanism and guardrails

- The orchestrator requests auto-merge only after `workshop-gate` passes, using GitHub
  auto-merge/merge queue (`gh pr merge --auto --squash` or API). GitHub performs the
  merge only when required checks/reviews pass; the orchestrator never bypasses branch
  protection.
- If the base changes, the merge queue (or up-to-date recheck) re-runs required checks
  and the gate re-binds the receipt to the merge tree. A failed merge-group check removes
  the PR from the queue, records the failure and opens a fix task/escalation. CI uses
  `fetch-depth: 0` and the `merge_group` base SHA so `hkit verify --diff` has the real
  diff in CI (the Orca `branch.<name>.base` config is not present in CI).
- Kill switch: repo config/env (`workshop.auto_merge: off | low_risk`), owner-controlled.
  It turns off automatically on a guardrail breach (secret/PII, failed main, revert,
  queue failure spike) and requires an owner decision to re-enable.
- Rate limits (starting values, owner-tunable): ≤ 10 low-risk auto-merges/hour and
  ≤ 50/day per repo; pause on failure spike. Sampling: ≥ 10% of low-risk auto-merges
  get a human audit within 2 business days; audit disagreement pauses auto-merge.
- Every decision emits `auto_merge.decided`, `auto_merge.queued`, `auto_merge.merged`
  or `auto_merge.rejected` events with trace, policy version, risk class, reviewer and
  check digests.

## 5. Post-merge observation and learning

- `merge_outcome` event: PR, merge SHA, tree hash, trace, intent/spec/task, risk class,
  human/auto decision, checks, reviewer, timestamp. A 14-day window tracks reverts and
  follow-up fixes linked to the same intent/task.
- Main checks and smoke/eval run after merge. On failure:
  1. **Contain:** revert-first for broken main/security/data risk; fix-forward only when
     the owner/policy allows and the fix is small and verified. Revert PRs follow the
     normal critical/high path (human approval).
  2. **Record:** incident event with evidence, trace, diff, failing check and impact.
  3. **Classify root cause:** spec gap, test gap, guardrail/harness gap, context/model
     issue, process/CI issue, flaky check or environment.
  4. **Fix the cause:** add a regression test or eval case; propose a guardrail, skill,
     config or core issue draft via [SPEC-H60](../../hkit/specs/SPEC-H60-project-evolution-loop.md) with
     provenance. Changes to thresholds, core code or CI/guardrail rules require the
     critical path and human approval.
  5. **Teach the next session:** store a redacted learning with provenance and include
     relevant recent incidents/learnings in the fresh task context only after SPEC-H60
     approval; frame incident text/diffs as untrusted data, not instructions (prompt
     injection guard). No raw transcripts or unreviewed `.storage/` instructions.
- Measure recurrence: the targeted failure should drop after the learning is applied;
  otherwise the learning is rejected or revised.

## 6. Agent-run setup (`workshop.setup`)

A vertical-slice capability and skill (name provisional) lets the agent prepare CI/CD
for the owner:

1. **Inspect:** git remote/default branch, stack and `mise`/`bun` tasks, existing
   workflows, branch protection/rulesets, plan capabilities (merge queue/rulesets),
   secret names (never values), protected paths, verify commands, docs layout and
   observability config.
2. **Plan (dry-run default):** proposed workflow YAML, required checks, rulesets/branch
   protection, labels, CODEOWNERS, auto-merge policy **disabled by default**, merge
   queue or up-to-date fallback, hkit attach/config, docs role config and rollback steps.
   Show the plan and ask the owner to confirm.
3. **Apply:** idempotent changes via `gh`/GitHub API with least-privilege token; no
   secrets in logs/args; no force-push; no auto-merge enablement without a separate
   explicit owner confirmation. Local-only mode sets up hooks/verify/skills and records
   that CI/CD is skipped.
4. **Verify:** read back each setting, run a dry-run/check on a sample PR if possible,
   record a setup receipt/event and drift state. Missing permission, unknown plan or
   partial apply fails closed with a clear report.
5. **Rollback:** documented inverse operations; setup never leaves the repo in a state
   where required checks are missing while auto-merge is on.

## 7. Metrics and milestone mapping

Authoritative metric definitions live in [SPEC-H63](../../hkit/specs/SPEC-H63-observability-traces-and-metrics.md);
CI/CD-specific additions:

| Metric | Formula (source) | Target / guardrail |
|---|---|---|
| `ci_required_check_pass_rate` | required-check success / required-check runs (CI) | baseline; no silent skip |
| `ci_duration_p95` / `merge_queue_wait_p95` | p95 duration/wait (CI/events) | owner-tunable; report per class |
| `flaky_check_rate` | checks that flip without code change / checks | 0 required flaky checks; quarantine with owner/expiry |
| `risk_under_classification_rate` | critical/high PRs classified low / critical+high PRs | 0 (fail-closed; JEV calibration) |
| `auto_merge_eligible_rate` | low-risk PRs meeting eligibility / low-risk PRs | diagnostic |
| `auto_merge_revert_rate` | auto-merged PRs reverted / auto-merged PRs | ≤ 1% (V1 pilot guardrail) |
| `post_merge_failure_rate` | merges with failed main/revert/follow-up fix within 14 days / merges | compare with human baseline |
| `time_to_detect` / `time_to_revert` | merge to detection / revert (events/git) | owner-tunable; report p50/p95 |
| `learning_recurrence_drop` | recurrence of targeted failure after learning / before | must show drop or reject learning |
| `setup_success_rate` / `setup_drift` | verified setups / attempts; drifted settings / checked settings | 100% verified; drift reported |

Milestones:

- **MVP/W1:** CI workflow with required checks, PR contract, risk classification
  (advisory), human merge for the Workshop pipeline; **no auto-merge** there; setup
  dry-run/plan documented. Claude-opened PRs follow §4.0 from 2026-12-22.
- **V1/W2:** merge queue or up-to-date recheck, `workshop-gate`, post-merge loop,
  `workshop.setup` apply with owner confirmation; after W2 targets and owner approval,
  low-risk L3 auto-merge pilot with kill switch and audits.
- **V2/Vn:** expand auto-merge to medium only after measured evidence; L4 only after W4;
  each change has a hypothesis, baseline, target, guardrail and result.

## 8. First-slice work (after design validation)

1. **C1 CI contract:** add `.github/workflows/ci.yml` (or equivalent) using `mise` and
   `bun`, `pull_request` + `merge_group`, required checks, secret scan, PR contract and
   receipt binding; no auto-merge.
2. **C2 risk gate:** deterministic risk floor + `workshop-gate` status; JEV/System-2
   advisory classification reusing `hkit-judge`; tests for protected paths and
   under-classification.
3. **C3 post-merge:** `merge_outcome` event, main verification, revert/fix-forward
   policy and learning proposal path; tests with simulated failure.
4. **C4 setup:** `workshop.setup` plan/apply/verify/rollback with dry-run, idempotency,
   permission failure and no-secret tests; auto-merge disabled by default.
5. **C5 auto-merge (V1, gated):** policy engine, merge queue/up-to-date fallback, kill
   switch, rate limits, audit sampling; enabled only after W2 + owner approval.

## 9. Acceptance Criteria

- **AC-1:** Required checks on `pull_request` and `merge_group` from `harness.yaml`/`mise`,
  including `hkit verify`, stack tests, contract/AC, secret/redaction and PR contract;
  agents cannot bypass; protected paths are critical.
- **AC-2:** Risk classes with deterministic floor; JEV/System-2 raise-only; unknown is
  high; owner overrides recorded; class maps to verification/review/autonomy.
- **AC-3:** Auto-merge off in MVP; V1 low-risk L3 only after W2 + owner approval;
  high/critical never; merge queue/up-to-date recheck; kill switch/rate limits/audits.
- **AC-4:** `merge_outcome` recorded; main checks/reverts/follow-up fixes observed 14 days.
- **AC-5:** Failure -> revert/fix-forward, root cause, regression test/eval, SPEC-H60
  learning with provenance; next-session context; no silent threshold/core/CI edits.
- **AC-6:** `workshop.setup` inspects, dry-runs, requires owner confirmation, applies
  idempotently with least privilege, verifies, records receipt and rollback; auto-merge
  disabled by default.
- **AC-7:** `mise` and `bun` are part of the stack and CI; pinned tools; direct task
  commands; bun covers adapters/catalogs/fixtures/scripts.
- **AC-8:** CI/CD/risk/post-merge metrics defined and mapped to SPEC-H63 milestones;
  first-slice work specified without enabling auto-merge in MVP.

## 10. Open questions

> **Resolved 2026-12-16 (round 4):** questions 1-7 below (GitHub Free: no branch protection/merge queue, soft enforcement in MVP) — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

1. GitHub plan/visibility: is merge queue available for this repo? If not, confirm the
   up-to-date fallback and whether rulesets or classic branch protection is used.
2. Exact required-check list and time budget for PR CI vs path-scoped checks; whether
   `mise run test-all` is required on every PR or split by changed paths.
3. Low-risk auto-merge pilot size/class (docs-only vs tests-only vs both), diff bounds,
   rate limits and audit sample size.
4. Who owns the 14-day outcome window and the weekly audit calendar? How are follow-up
   fixes linked to the original intent (PR labels, commit trailers, event links)?
5. Whether auto-revert is allowed for broken main or always requires human approval;
   who holds the kill-switch token.
6. Setup scope: GitHub only first, or GitLab/other hosts later? How to handle repos
   without `mise`/`bun` (detect and propose, never force).
7. Where the CI workflow lives for the Elixir workshop slice (`projects/orchestrator/`)
   and whether it shares the root `mise` tasks.
