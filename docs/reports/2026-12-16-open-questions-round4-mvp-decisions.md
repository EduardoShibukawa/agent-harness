---
type: Report
title: "Open Questions Round 4 — MVP Decisions and Task Plan (2026-12-16)"
date: 2026-12-16
status: reference
rag_index: false
tags: [decisions, open-questions, mvp, workshop, tasks, ci, risk, ac-contract]
related:
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-open-questions-round2.md
  - docs/reports/2026-12-16-design-set-round3-validation.md
---

# Open Questions Round 4 — MVP Decisions (2026-12-16)

The owner delegated the remaining open questions to the task-creation window (Opus 5.5),
using its own recommendation. No accepted safety invariant changes: no auto-merge in MVP,
critical/high stay L1, hooks/verify are never bypassed, Bronze stays read-only. Each
decision below can be reverted by an owner decision event. Items marked **ESCALATE**
need an owner answer before the step that depends on them.

## 1. Measured facts behind the decisions

- `gh api .../branches/main/protection` and `.../rulesets` return `403 Upgrade to GitHub
  Pro or make this repository public`: the repo is private on GitHub Free, so branch
  protection, rulesets and merge queue are unavailable today.
- `mise install erlang@29.2 elixir@1.20.5-otp-29` installs precompiled binaries;
  `elixir --version` reports `Elixir 1.20.5 (compiled with Erlang/OTP 29)`.
- `RunMetrics.success_rate` lives in `crates/hkit-core/src/metrics.rs:30` (spans OK / total).
- `redact_text` is `data-ml/src/hkit_data/medallion.py:144`; no `hkit-redact` script exists.
- No `.github/`, no `actionlint`, no `gitleaks` locally.

## 2. SPEC-H61 / SPEC-H62

| Q | Decision |
|---|---|
| Q8 capability API | Names are `<slice>.<verb>` (`repo.read_file`, `repo.search`, `state.task_get`, `harness.verify`, `harness.fast_check`). Each capability has an integer major version `v`; a breaking change bumps `v` and the previous `v` stays one milestone. Request: `{"id","cap","v","args","idempotency_key"?}`. Response: `{"id","ok":true,"result","receipt"}` or `{"id","ok":false,"error":{"code","message","retryable","hint"}}`. Codes are `UPPER_SNAKE`: `CAP_UNKNOWN`, `CAP_VERSION`, `SCOPE_DENIED`, `INVALID_ARGS`, `TIMEOUT`, `HARNESS_FAILED`, `SANDBOX_DENIED`, `INTERNAL`. The envelope is Elixir-internal (host and runner are both Elixir) and lives in the capability slice with typespecs and fixture tests; cross-language payloads reuse `schemas/evidence_receipt.schema.json`. Results over 4 KB are stored as `.storage/orchestrator/artifacts/<blake3>` and returned by hash. |
| Q13 scout bot | Not in MVP. Revisit after V1/W2 as a separate spec; it never shares the workshop queue. |
| Q14 dream scheduling | MVP: manual `--once` only. V1: weekly Orca automation after owner approval, 200k-token cap per run, stops on usage-limit errors. |
| Q15 acceptance | ADR-H10..H12 move to `Accepted`; SPEC-H61..H66 are accepted for MVP scope in their body text, but their frontmatter stays `status: draft`: the contract gate (`crates/hkit-core/src/contract.rs`, `evaluate_docs`) requires every AC of a non-draft spec to be covered by a task and cited by a test, so the flip happens per spec once its ACs have tasks and tests. |
| Design/JUDGE rubric (MVP) | JUDGE = (1) deterministic packet check: every required field non-empty (`intent_contract`, design, FR, NFR, stack, milestones, draft tasks, open-question answers), every draft task has ≥1 AC that validates against `ac_contract`, a risk class and no open blocking question; (2) System-2 review by a different model family than the design agent, recorded as a `validation_verdict`; (3) human approval for critical/high. JEV is not used in MVP (no endpoint); its slot is recorded `not_measured`. |
| Workflow state names | Frozen as written in SPEC-H62 §3. |
| T6 PR step | Workers never push. The T6 demo uses a local PR adapter that writes the PR contract body and records `pr.opened`; the real dogfood PR (MVP exit) is pushed and merged by the owner (**ESCALATE** at that step). |

## 3. SPEC-H63 observability

1. Backend: local OTLP JSON only in MVP; optional collector (`scripts/start_otelcol.ts`) in V1; no dashboard.
2. Keep the repo-owned OTel GenAI mapping; OpenInference is optional for Phoenix users later.
3. W2+ numeric targets stay as written (starting values); the owner reviews them after the MVP baseline. Weekly owner audit: 10 items or all if fewer.
4. Retention 90 days metadata/rollups, 30 days redacted artifacts, event log/receipts kept. No at-rest encryption in MVP (local disk, `.storage/` git-ignored); `VACUUM INTO` backup before any schema migration; no external export in MVP.
5. No semantic judge in MVP (O4 is V1). Calibration set ≥ 20 owner-labelled items.
6. O3 adds `span_ok_rate` and `task_success_rate`; `success_rate` stays as a serialized alias until V1, then is deleted.
7. No alerts in MVP; observability signals stay out of the scout bot.

## 4. SPEC-H64 CI/CD and setup

1. **No branch protection/rulesets/merge queue on the current plan (§1).** MVP uses
   soft enforcement: `ci.yml` runs on `pull_request` and `merge_group`; the human merge
   recipe requires `gh pr checks <n>` all green plus a valid receipt; the setup plan
   reports protection as `unavailable_on_plan`. **ESCALATE:** upgrade to GitHub Pro (or
   make the repo public) to get enforced required checks before V1/W2.
2. Required jobs on every PR (ubuntu-latest, budget p95 ≤ 15 min): `lint` (fmt+clippy),
   `test` (`mise run test-all`), `verify` (`hkit verify --diff --ratchet --layer all` with
   a freshly built `hkit`), `workshop` (format/compile -W/test when `projects/orchestrator/**`
   changes), `secret-scan` (gitleaks action pinned by SHA). Path-scoping only after p95 > 15 min.
3. Auto-merge pilot (V1 only): non-policy docs first, ≤ 200 changed lines, ≤ 3/day, 20%
   audit for the first 20 then 10%.
4. Owner owns the 14-day window and weekly audit. Links use commit trailers
   `Intent:`, `Spec:`, `Task:` and `Fixes-Merge: <sha>` for follow-ups.
5. No automatic revert; revert needs human approval. Kill switch: repo variable
   `WORKSHOP_AUTOMERGE` (owner-held), default `off`.
6. GitHub only. Repos without `mise`/`bun`: detect and propose, never force.
7. The workshop job lives in the root `ci.yml` and calls root `mise run workshop:*` tasks.

## 5. SPEC-H65 risk and review

1. No JEV endpoint is configured; R1 is deterministic only. JEV stays advisory for ≥ 20 PRs before any blocking use (SPEC-H01).
2. The floor is pure logic in `hkit-core` (`risk.rs`, a built-in table like
   `DEFAULT_PROTECTED_PATHS`, plus `harness.yaml` `protected_paths` mapped to critical).
   Output contract: new `schemas/risk_assessment.schema.json`
   (`additionalProperties: false`). Changing the table is a critical change owned by the owner.
3. Keep the small role set; stage role cards are profiles of one role until T7 shows a need.
4. Dialyzer: not in MVP CI; nightly advisory in V1. Tidewave `project_eval`: human dev only, never agent runtime.
5. Tucupi: deferred to V1+, CLI first; keep the current frontmatter.
6. Follow-up linkage: the commit trailers in §4.4.

## 6. SPEC-H66 acceptance criteria

1. Schema-first: `schemas/ac_contract.schema.json` (one AC object, fields as SPEC-H66 §2).
   Task files keep `acs: [AC-n]` references; the design packet carries full AC objects.
2. UX tooling (V1): Playwright + existing `vision_judge`; bounds set in A3.
3. Owner labels calibration items; recalibrate on model/prompt change; System-2 uses a
   model family different from the implementer.
4. V1: property tests (StreamData) only for event-log projection and the state machine; no TLA+/Lean before V2.
5. Only hook p95 < 50 ms is repo-wide; other performance thresholds are per project.
6. MVP docs recipe = existing link/frontmatter/INDEX checks; OKF/Tucupi in V1+.

## 7. MVP task plan (priority order)

Workers run on Pi + NVIDIA (`nvidia/nvidia/nemotron-3-ultra-550b-a55b`) in child
worktrees of `EduardoShibukawa/basslet`; the coordinator merges locally, never pushes.

| Task | Slice | Risk | Depends on |
|---|---|---|---|
| SPEC-H62 T00 repo contract | T0 | critical | — |
| SPEC-H62 T01 Mix skeleton | T1 | medium | T00 |
| SPEC-H62 T02 `hkit-redact` CLI | T2 | high | — |
| SPEC-H62 T03 event log store | T2 | high | T01 |
| SPEC-H62 T04 redaction port + projection + restart | T2 | medium | T02, T03 |
| SPEC-H63 T01 trace context + span writer (O1) | O1 | medium | T01 |
| SPEC-H62 T05 task supervisor | T3 | medium | T04 |
| SPEC-H62 T06 escalation packet + queue | T3 | medium | T05 |
| SPEC-H62 T07 capability registry (read-only) | T4 | high | T03 |
| SPEC-H62 T08 `hkit` Port + `harness.verify` receipt | T4 | high | T07 |
| SPEC-H62 T09 explicit-trigger fast-check (A5) | T4 | medium | T08 |
| SPEC-H62 T10 sandbox runner + JSON-lines | T5 | high | T07 |
| SPEC-H62 T11 OS sandbox + denial tests | T5 | critical | T10 |
| SPEC-H66 T01 `ac_contract` schema (A1) | A1 | critical | — |
| SPEC-H65 T01 risk floor core (R1) | R1 | critical | — |
| SPEC-H65 T02 `hkit risk` CLI + schema (R1) | R1 | critical | R1 T01 |
| SPEC-H62 T12 intent/design/JUDGE gate | T6 | high | T06, SPEC-H66 T01 |
| SPEC-H66 T02 AC recipe verifier (A1) | A1 | high | T08, T12 |
| SPEC-H64 T01 CI workflow (C1) | C1 | critical | T00, T01 |
| SPEC-H64 T02 setup inspect/plan/verify (C4) | C4 | high | T07 |
| SPEC-H62 T13 end-to-end demo + O2 trace | T6/O2 | high | all above |
| SPEC-H63 T02 metric projection (O3) | O3 | high | T13 |
| SPEC-H62 T14 Elixir eval kit + code-mode keep/drop | T7 | medium | T13 |
| Dogfood PR on this repo (MVP exit) | exit | — | coordinator/owner push/merge via `gh` (see §8) |

## 8. Artisanal harness and GitHub access (owner follow-up, 2026-12-16)

- **Harness is artisanal per repo, not a frozen preset.** `hkit` is the shared
  deterministic substrate; each installed repo composes its own harness from project
  conventions/rules, skills, hooks/guardrails, verify commands/path rules, profiles,
  packs/verifiers and thin host shims (SPEC-H59 AC-7, ARQ-H03 §1.10, ADR-H07). The
  safety floor (Bronze read-only, secret/PII redaction, fail-closed verification,
  receipts, no bypass) stays fixed; project craft can be added, tuned and removed.
  SPEC-H60 evolution may propose changes to this project craft; it cannot weaken the
  floor. Full setup flow remains in V1/SPEC-H59, not in the MVP task list.
- **GitHub access:** owner granted the windows permission to make changes via `gh`.
  `gh` is authenticated for `EduardoShibukawa/agent-harness`; the branch
  `EduardoShibukawa/basslet` is pushed. The repo is private on GitHub Free, so branch
  protection/rulesets/merge queue still return 403; the soft CI + `gh pr checks` rule
  from §4 stands until the owner upgrades or makes the repo public. Workers still do
  not push by default; the coordinator/owner window pushes commits and opens/merges PRs
  through `gh` within the approved gates (no auto-merge in MVP).
