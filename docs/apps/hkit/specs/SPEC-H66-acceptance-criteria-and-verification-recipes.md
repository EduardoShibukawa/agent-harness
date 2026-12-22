---
type: Spec
id: SPEC-H66
title: "Acceptance Criteria, Verification Recipes and Definition of Done"
description: "Defines testable acceptance criteria and executable verification recipes by artifact type (API contract, CLI, UX, harness/judge, docs, schema/migration, observability, sandbox, CI/setup, performance), and the fail-closed Definition of Done gate with evidence bound to the final tree."
rag_index: false
tags: [spec, acceptance-criteria, verification, definition-of-done, judge, jev, ux, cli, api, docs, adlc]
related:
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
  - docs/reports/2026-12-16-web-research-addendum.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-17T00:00:00Z
horizon: V2
adrs: [ADR-H09, ADR-H10, ADR-H11, ADR-H12]
status: active
delivery: partial
delivery_note: "T04-T08 missing"
acs:
  AC-1: "Every acceptance criterion is observable, bounded and independently checkable; it names an oracle, a recipe, expected result and evidence artifact; vague criteria are rejected before tasks are materialized."
  AC-2: "A verification recipe exists per artifact type: API contract, CLI, UX, harness/judge, schema/migration, docs, observability/metrics, sandbox/security, CI/setup and performance."
  AC-3: "The harness/JUDGE itself is verified: deterministic scorecard/base-commit/offline/tamper tests, schema validation, calibration set, JEV vs System-2/human agreement, under-classification 0, frozen threshold and adversarial probes."
  AC-4: "Definition of Done is fail-closed: AC recipe pass on the final tree, valid receipt bound to the hash, tests intact, no skipped/zero-test PASS, docs updated, trace/evidence linked, required judge verdict and approvals present."
  AC-5: "API and CLI recipes call the artifact black-box (HTTP/in-process router/CLI spawn) with fixture inputs and assert status/exit codes, schema, errors, idempotency, auth/secret boundaries and negative cases."
  AC-6: "UX recipes use a feature map/user journey, statechart or flow, E2E/visual/accessibility checks and screenshot/video evidence; visual judge verdicts are schema-validated and calibrated."
  AC-7: "Docs, observability and data recipes check links/frontmatter/INDEX/staleness/doctests, trace span/attribute allowlist and redaction canaries, metric recomputation from source digest, and schema/migration compatibility."
  AC-8: "Recipes and Definition of Done are mapped to MVP/V1/V2 milestones and SPEC-H63 metrics; no auto-merge outside SPEC-H64; no claim of done without recorded evidence."
---

# SPEC-H66 — Acceptance Criteria, Verification Recipes and Definition of Done

> **Status:** Accepted for MVP scope (2026-12-16, round 4). Companion to
> [ADR-H12](../../../adr/ADR-H12-intent-first-design-gate-and-judge.md),
> [SPEC-H62](../../workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md) and
> [SPEC-H63](SPEC-H63-observability-traces-and-metrics.md).

## 1. Principles

1. **An AC is a contract, not a wish.** Every acceptance criterion states an observable
   outcome, a bounded scope, an oracle and how an independent verifier checks it. "Works
   correctly" is not an AC.
2. **ACs and recipes exist before implementation tasks.** The design agent writes ACs and
   recipes; the JUDGE gate reviews them with the design packet; only then are tasks
   materialized (ADR-H12).
3. **Evidence over claims.** A passing run must happen on the final tree after the last
   edit, with tests left intact (no deleted/weakened/skipped tests). Receipts are bound to
   the tree hash. Model self-reports and narratives are clues, not proof.
4. **Inverse trust pyramid.** Prefer hard-to-game checks in this order: codebase/API
   design -> compiler/static/unit checks -> contract/CLI/runtime checks -> formal/
   property/fuzz/security -> JEV/System-2 semantic review -> prose and human review.
   Human review remains mandatory where judgment or risk requires it.
5. **Different artifacts need different recipes.** API, CLI, UX, harness/judge, docs,
   observability, data and performance have distinct oracles; one test style cannot prove
   all of them.
6. **Fail closed.** Missing recipe, missing evidence, invalid receipt, stale result,
   skipped/zero-test run or uncalibrated judge blocks `done`; it does not become a warning.

## 2. Acceptance criterion contract

A task's ACs use a compact machine-readable block (schema to be added later) or the same
fields in Markdown:

```yaml
- id: AC-1
  statement: "POST /tasks rejects a missing intent_id with 422 and error code INTENT_REQUIRED"
  kind: api_contract          # api_contract | cli | ux | judge | schema | docs | trace | sandbox | ci | perf
  given: "a valid task payload without intent_id"
  when: "POST /tasks is called"
  then: "status 422, JSON pointer /error/code == INTENT_REQUIRED, no task row created"
  recipe: "uv run pytest tests/test_tasks_api.py::test_missing_intent -q"
  oracle: "HTTP status + JSON Schema + DB absence query"
  evidence: "receipt.json + request/response digests"
  risk_class: medium
  milestone: MVP
  independent_verifier: verifier-agent
```

Rules:
- Each AC has one observable outcome (multiple outcomes are split into separate ACs).
- `recipe` names a command/capability plus fixture and environment; it is runnable by a
  fresh verifier, not only by the implementer.
- `oracle` is deterministic where possible (exit code, schema, status, value, threshold,
  trace assertion, screenshot/state assertion). Judge/semantic oracles name the rubric,
  model/class, calibration and escalation rule.
- Every task links to intent, design, FR/NFR, milestone and risk class; ACs must be
  traceable in the PR contract and to evidence.

### 2.1 One home for task-scope fields

`touch`, `tests_frozen` and `done_when` are defined authoritatively in the frontmatter of
[templates/worker_brief.md](../../../../templates/worker_brief.md). [spec_contract.schema.json](../../../../schemas/spec_contract.schema.json)
validates their shape only; this spec, the validator rubric and the documentation index do
not restate or redefine them. A materialized task brief copies those keys verbatim from the
template and an AC contract never duplicates them — one definition, one validator, no new
template (subtract first).

## 3. Verification recipes by artifact type

| Artifact | Recipe | Oracle / evidence | Negative / guardrail cases |
|---|---|---|---|
| **API contract** | Validate schema (JSON Schema/OpenAPI/AsyncAPI), call a running endpoint or in-process router with fixture inputs; consumer/provider contract test | Status/headers/body schema/JSON pointers; request/response digest + receipt | Missing/invalid auth, malformed/oversized input, unknown ID, conflict/idempotency, error shape, no secret/PII in body/logs |
| **CLI** | Spawn the real binary with args/stdin/env fixture (black-box, not import); assert exit code, stdout/stderr schema, filesystem effects | Exit code + JSON schema/JSON pointer + stderr/stdout digest; timeout test | Bad args, missing file, non-interactive mode, permission denied, empty/zero-test output, secret not in argv/logs |
| **UX/UI** | Feature map + user journey; statechart/flow for states/errors/loading/empty; E2E browser interaction, accessibility checks, visual judge L0-L3 for changed UI | Screenshots/video + DOM/state assertions + visual verdict schema; human approval for critical UX | Error/empty/loading/slow paths, keyboard/focus, contrast, responsive breakpoint, no visual-only unverified claims |
| **Harness / JUDGE** | Deterministic scorecard + `hkit verify`; JEV System-1 -> System-2 cascade on a labeled calibration set and adversarial fixtures; base-commit config loading; offline/`skip`/`escalate`; tamper tests | Verdict schema (`validation_verdict`/`pr_scorecard`), confusion matrix, agreement with human/System-2, under-classification = 0, cost/latency; receipt | Risk-path misclassification, prompt injection in diff/brief, model off/error/timeout, schema-invalid verdict, same-family reviewer, PR trying to disable judge |
| **Schema / migration** | JSON Schema validation; fixture set; migration up/down on a copy; backward/forward compatibility; idempotent re-run | Schema pass + data invariants + rollback result + receipt | Corrupt/unknown fields, null/empty, duplicate keys, partial migration, rollback, PII/secret canary |
| **Docs** | Link check, frontmatter/OKF validation, `INDEX.md` entry, Diátaxis type, stale/verification status, ExDoc `@doc`/doctests, examples run | Check output + link/schema report + doctest pass; review acceptance | Broken links, missing frontmatter, duplicate source of truth, stale claims, agent-generated doc without provenance/verification |
| **Observability / metrics** | Assert required spans/attributes from allowlist; canary redaction; recompute metric from `source_digest`; coverage rule | Trace tree fixture + allowlist assertion + recomputed value equals recorded; below-coverage -> `insufficient_data` | Missing child span, forbidden content in span, secret/PII canary, tampered source, stale definition version |
| **Sandbox / security** | Denial tests for filesystem escape, network, env secrets; timeout/process-group kill; privilege/shell/deploy grants | Denied + event counted; no orphan process; no secret leak | Prompt-injection code, symlink/path traversal, fork bomb/timeout, missing binary, sandbox setup failure -> fail closed |
| **CI / setup** | Dry-run plan, apply on fixture repo, idempotent re-run, verify read-back, rollback; required checks on `pull_request` and `merge_group` | Settings snapshot + gate status + receipt; drift report | Missing permission, unknown plan (no merge queue), partial apply, auto-merge disabled by default, no secret in plan/logs |
| **Performance** | Benchmark/hypothesis with environment and sample size; threshold or regression budget | Measured before/after with interval/percentile; no claim without measurement | Warm/cold cache, concurrency, memory/CPU limits, flaky environment; do not optimize without a written reason (ADR-H09) |

For Elixir artifacts, the default recipe adds `mix format --check-formatted`, `mix compile
--warnings-as-errors`, Elixir 1.20 type/verified-bug feedback, ExUnit/doctests and optional
Dialyzer; OTP behavior (supervision/crash recovery/timeouts) uses failure-injection tests,
not only pure-function tests.

### 3.1 UX evidence: screenshots, video and traces

Screenshots and video are first-class evidence for UI changes, but they never replace
behavioral/accessibility assertions:

- **Screenshots of named states at each required viewport:** loaded, submitted, validation
  error, empty, loading, success and the scrolled-to-control state; narrowest supported
  width, common phone/desktop sizes and larger text. Capture focused component shots for
  local changes and full-page shots for composition/navigation/long content.
- **Video/recording for journeys and motion:** use short recordings when transitions,
  loading/flicker, layout shift, focus movement or multi-step flows matter; a final
  screenshot cannot show what happened between states. The recording links to the AC it
  supports and is stored as a content-addressed artifact.
- **Playwright trace on failure:** keep trace/screenshot/video on failure (`trace:
  'retain-on-failure'`, `video: 'retain-on-failure'`), openable with
  `npx playwright show-trace`; successful runs keep only the required evidence to save
  space. Capture the browser/version, viewport sizes, commit and command run.
- **Deterministic visual baselines:** seed known data, fix locale/time zone, wait for
  fonts, disable animations that are not under test, mask dynamic values only when they
  are outside the assertion's purpose. Store baselines with the tests and review baseline
  changes like source; an agent must not regenerate all snapshots after a failure.
- **Separate checks:** functional assertions (user-visible outcomes, network requests),
  accessibility (role/name, keyboard/focus order, ARIA snapshot, contrast), and visual
  comparison (`toHaveScreenshot`, max diff pixels) are separate ACs/recipes. A pixel diff
  says something changed; a human or calibrated visual judge decides whether it is
  acceptable.
- **Reviewer note:** for critical UX, a human reviewer records what states/sizes were
  inspected and the verdict, with links to the evidence.
- **Privacy/redaction:** capture UX artifacts only from seeded fixture data and synthetic
  accounts. Screenshots, video and Playwright traces can include page text, network
  bodies, cookies and storage; keep raw artifacts under `.storage/` content-addressed and
  reference them by hash instead of uploading them from non-fixture runs. Run the
  redaction/canary check before attaching any artifact to a PR; never expose real
  secrets/PII/customer data in traces.

References: [Playwright visual comparisons](https://playwright.dev/docs/test-snapshots),
[Playwright trace viewer](https://playwright.dev/docs/trace-viewer),
[Factory: visual regression with coding agents](https://factory.com/articles/coding-agent-visual-regression-testing),
[Paqad: verify the real interface](https://paqad.ai/articles/make-ai-coding-workflow-verify-the-actual-interface/),
[17th Street Labs: browser recordings](https://17thstreetlabs.com/blog/agents-that-see-the-ui),
[ScreenshotNeo: visual testing with agents](https://screenshotneo.com/blog/visual-testing-ai-coding-agents),
[Chrome DevTools for agents](https://developer.chrome.com/blog/p2er-ui-verification-with-devtools-for-agents).

### 3.2 Fast inner loop, watch mode and hot reload

Fast feedback shortens the edit-compile-test loop, but a watch/reload signal is a
development sensor, not acceptance evidence:

- **Tiered loop:** start with the smallest semantic check (`mix compile
  --warnings-as-errors`, Elixir 1.20 type feedback, `cargo check`, `tsc --noEmit`,
  formatter), then the focused test owning the changed behavior, then the smallest runtime
  check, then broader affected checks and full `hkit verify`/release evidence. Do not run
  the largest suite on every edit; do not call done from a fast check that omits the
  claimed behavior.
- **Agent-aware watching:** watchers calibrated for human save/think pacing misfire on an
  agent that edits many files faster than the debounce; intermediate states look like
  real errors and feed back into the agent's reasoning. Prefer an explicit trigger after
  the agent finishes a coherent edit set (trigger file/Enter, e.g. `rewatch`; JSON events
  from `watchexec`) over a continuous reload stream. Debounce and ignore transient
  intermediate states; never treat stale output as current evidence.
- **Hot reload is dev-only:** Elixir dev recompilation/Phoenix LiveReload and Rust
  hot-lib-reloader/Subsecond/Leptos/Trunk-style reload help explore behavior, but cannot
  reload signature/struct-layout/generic changes safely and can keep old process state
  (Elixir hot upgrade needs `code_change/3`/state migration and can hit `:not_purged`).
  Restart clean for state/layout changes and run the acceptance recipe on the fresh
  process/tree.
- **Noisy-loop guard:** if watch output repeats identical errors or invalidates edits in
  progress, stop the watcher, finish the edit set, then compile/test once. Record the
  final command + exit code + receipt, not the watcher log alone.
- **Tidewave/ElixirLS:** runtime introspection and code intelligence are fast guides;
  `project_eval` is privileged and dev-scoped, never the acceptance oracle by itself.

References: [rewatch](https://github.com/holovskyi/rewatch),
[watchexec vs bacon](https://clis.dev/compare/watchexec-vs-bacon),
[hot-lib-reloader](https://github.com/rksm/hot-lib-reloader-rs),
[Subsecond](https://docs.rs/subsecond/latest/subsecond),
[The Hot-Reload Loop Your Coding Agent Polluted](https://tianpan.co/blog/2026/06/01/the-hot-reload-loop-your-coding-agent-polluted),
[Spotify Honk feedback loops](https://engineering.atspotify.com/2025/12/feedback-loops-background-coding-agents-part-3),
[Codecentric: bottleneck in the AI coding loop](https://www.codecentric.de/en/knowledge-hub/blog/the-bottleneck-in-the-ai-coding-loop).
See [web-research-addendum.md](../../../reports/2026-12-16-web-research-addendum.md).

### 3.3 One bounded recipe and one executed-test receipt per artifact type

The table above states, per artifact type, the oracle and the negative/guardrail cases. Each
type has exactly **one** executable recipe — a bounded command with a fixed fixture,
environment and sample size — and exactly one **executed-test receipt** proving it ran on the
final tree. This is the executable form of the same single recipe, not a second recipe; do not
add a per-type template (subtract first).

| Artifact kind (`kind`) | One bounded recipe (fixture + fixed scope) | Executed-test receipt (`evidence_receipt.schema.json`) |
|---|---|---|
| `api_contract` | `cd data-ml && uv run pytest -q tests/test_verify_api.py` | PASS, `tests_run > 0`, `command` = recipe, tree hash = final tree, request/response digests |
| `cli` | `cd data-ml && uv run pytest -q tests/test_verify_cli.py` | PASS, exit-code/stdout digests, no secret in argv, tree hash = final tree |
| `ux` | `cd data-ml && uv run pytest -q tests/test_verify_ui.py` | PASS, seeded-fixture screenshot/state assertions + redaction canary, tree hash = final tree |
| `judge` | `cd data-ml && uv run pytest -q tests/test_judge.py tests/test_judge_cascade.py` | PASS, verdict schema valid, under-classification 0, tree hash = final tree |
| `schema` | `cd data-ml && uv run pytest -q tests/test_contracts.py` | PASS, fixture set + up/down + compatibility, tree hash = final tree |
| `docs` | `hkit verify --layer contract` | PASS, `layers_checked` includes `contract`, link/frontmatter/INDEX clean, tree hash = final tree |
| `trace` | `cargo test -p hkit-cli tool_spans` | PASS, allowlist assertion + redaction canary, recomputed metric, tree hash = final tree |
| `sandbox` | `cd data-ml && uv run pytest -q tests/test_bronze_jail.py` | PASS, denied probes + event counted, no orphan/leak, tree hash = final tree |
| `ci` | `mise run ci-gate` | PASS, dry-run/apply snapshot + gate status, no secret in plan, tree hash = final tree |
| `perf` | `hyperfine --warmup 3 --runs 10 '<under-test command>'` with an env digest | PASS, median + interval with sample size and environment, tree hash = final tree |

An **executed-test receipt** is the single `evidence_receipt` (schemas/evidence_receipt.schema.json)
emitted by that one recipe after the last edit: `verdict: PASS`, `tests_run > 0`, `command` equal
to the bounded recipe, and `working_tree_hash` bound to the final tree (`git_sha` at verification
time). A narrative, a cached receipt from an earlier tree, a skipped/zero-test run, or a tampered
receipt is **not** an executed-test receipt and fails closed (§5, AC-4). The recipe and its
receipt are named in the task brief's `done_when` (the single source of truth, §2.1) and traced in
the PR contract; no claim of `done` without one.

## 4. Verifying the JUDGE (harness, design gate and review)

JUDGE is both a gate and a subject under test:

- **As a gate:** deterministic checks plus JEV System-1 plus System-2 `G0/G1/G2` plus
  human approval where required; verdict must validate against the canonical schema; a
  missing/invalid/offline verdict fails closed or escalates per policy.
- **As a subject (calibration):** build a labeled set (≥ 20 real PRs/designs in
  `advisory` before any `blocking`, per SPEC-H01; balanced across risk classes; include
  code/math/logic and reference-free/style-adversarial cases). Freeze threshold `τ` on a
  development split and replay on a held-out split before enabling blocking.
- **Metrics:** accuracy/agreement with human labels, calibration error (ECE) or
  confidence-vs-correctness AUROC, escalation rate, cost/latency, under-classification
  rate (critical/high labeled low must be 0), reviewer false-positive rate, and verdict
  reproducibility/variance (repeat runs).
- **Evidence on JEV limits:** "JEV-as-a-Judge: Accept When Confident, Escalate When
  Unsure" (arXiv 2609.26550) reports near-generative accuracy where the verdict can be
  read off the text, weaker performance where the verdict must be derived (math/code/
  logic), ~0.15 s median and ~0.36% of fee, and confidence routing helps. Braintrust's
  evaluation similarly recommends JEV as a lower-cost first pass for lower-risk/less
  complex correctness checks and a reasoning model as final reviewer for complex code,
  math or high-risk decisions. MLflow/LangChain/SREGym reports show similar cost/latency
  and cascade gains. Therefore JEV is a **first pass**, not the sole gate for critical/
  high-risk or complex code review.
- **CI tests for the judge:** base-commit config loading (PR cannot disable its judge),
  `stdin=DEVNULL` + `HG-STOP-OK` receipt check, offline fallback, distinct-family reviewer,
  risk-class raise-only, disagreement logging, schema validation and adversarial probes.
- **Design gate:** the design packet (intent contract, design, FR/NFR, stack, milestones,
  draft tasks, answers to open questions) is judged for completeness, internal
  consistency, testability of ACs, risk and VSA/750L before task materialization.

## 5. Definition of Done

A task is `done` only when all of these hold and are recorded as events/receipts:

1. **Intent/design/JUDGE:** intent contract exists, design packet passed JUDGE, task is
   linked to FR/NFR/milestone/AC/risk class and was materialized only after PASS.
2. **Implementation:** change is within scope, follows VSA (ADR-H09), files `<= 750`
   lines, no forbidden patterns/secret/PII; implementer self-checks.
3. **Independent verification:** fresh verifier runs every AC's one bounded recipe (§3.3)
   on the final tree after the last edit; required checks pass (`hkit verify`, stack tests,
   contract/CLI/UX/judge/docs checks); one executed-test receipt per AC is bound to the final
   tree hash; tests not deleted/weakened/skipped; `0 tests` or skipped required check is not PASS.
4. **Review:** reviewer != implementer, fresh context; risk-tiered review verdict and
   human approval where required; findings resolved; no open blocking comments.
5. **Evidence:** trace_id/span_id, receipt, artifacts/screenshots/digests and eval
   records attached; all ACs traced in the PR contract; docs updated (or explicitly not
   needed with reason).
6. **Guardrails:** no open escalation, no kill-switch/secret/scope violation; auto-merge
   only per SPEC-H64; milestone/observability metrics updated.
7. **Learning:** repeated failures/incidents feed SPEC-H60 with provenance; no silent
   threshold/core/CI change.

Manual "it looks good" or an agent narrative never satisfies an AC. If an AC cannot be
verified, the task is `failed`/`escalated`, not `done`.

## 6. Milestone mapping

- **MVP:** AC contract fields; recipes for API contract, CLI, harness/JUDGE, docs and
  observability; explicit-trigger fast-check capability (SPEC-H62 T4) emits edit/first-
  signal events; T6 dogfood demonstrates recipes + receipt + verifier independence +
  human merge; no auto-merge.
- **V1:** UX/E2E/visual recipes with screenshot/video/trace redaction, sandbox/security,
  migration, CI/setup, performance recipes; JEV/System-2 calibration and agreement
  recorded; docs role checks in gate; Definition of Done enforced in `workshop-gate`.
- **V2/Vn:** add property/fuzz/formal where risk justifies; improve visual/UX oracles;
  expand auto-merge classes only per SPEC-H64 evidence; each improvement measured.

## 7. First-slice work (after design validation)

1. **A1 recipes (MVP):** `ac_contract` schema/format; API/CLI/judge/docs recipes wired
   into the workshop verifier and T6 demo; receipt binding and final-tree check.
2. **A2 judge calibration (V1):** labeled set + replay tooling; JEV advisory for ≥ 20
   PRs/designs; record agreement, under-classification, cost/latency; no blocking until
   thresholds frozen and owner approves.
3. **A3 UX/UI recipe (V1):** feature map + statechart + E2E/visual/accessibility checks
   for repo UI fixtures (e.g., kinetix or workshop UI when it exists); seeded-fixture
   screenshots/video/trace evidence + canary check; visual judge schema validation.
4. **A4 Definition of Done gate (V1):** encode checklist in `workshop-gate`; fail-closed
   tests for missing/weak/skipped/zero-test evidence and stale receipts.
5. **A5 fast-check (MVP/V1):** explicit-trigger capability over the capability API that
   runs compile/type/lint/focused test after an edit set, emits `edit.applied` and
   `signal.emitted` events, returns compact actionable diagnostics, and never treats
   watch/hot-reload output as acceptance evidence.

Docs part (V1-S8, AC-1/AC-2): §2.1 makes the brief frontmatter the single source of truth for
`touch`/`tests_frozen`/`done_when` and §3.3 gives one bounded recipe plus one executed-test
receipt per artifact type; the spec stays `draft`, no new template is added, and the schema and
frozen-test parts remain in tasks T01/T02.

## 8. Acceptance Criteria

- **AC-1:** AC contract observable/bounded/independently checkable with oracle/recipe/
  expected/evidence; vague AC rejected before task materialization.
- **AC-2:** Recipes defined for API contract, CLI, UX, harness/judge, schema/migration,
  docs, observability/metrics, sandbox/security, CI/setup and performance. The docs part is
  §2.1 (brief as single source of truth) and §3.3 (one bounded recipe + executed-test receipt
  per artifact type); T01/T02 carry the schema and verifier parts.
- **AC-3:** JUDGE verification: deterministic/base-commit/offline/tamper/schema tests,
  calibration set, JEV vs System-2/human agreement, under-classification 0, frozen
  threshold, adversarial probes.
- **AC-4:** Definition of Done fail-closed: recipe pass on final tree, receipt bound,
  tests intact, no skipped/zero-test PASS, docs, trace/evidence, judge/approvals.
- **AC-5:** API/CLI recipes black-box with status/exit/schema/errors/idempotency/auth/
  secret negative cases.
- **AC-6:** UX recipes feature map/journey/statechart/E2E/visual/accessibility +
  seeded-fixture screenshot/video/trace evidence with redaction/canary + calibrated
  visual judge.
- **AC-7:** Docs/observability/data recipes check links/frontmatter/INDEX/staleness/
  doctests, span/attribute allowlist and redaction canary, metric recompute, schema/
  migration compatibility.
- **AC-8:** Recipes/DoD mapped to MVP/V1/V2 and SPEC-H63 metrics; no auto-merge outside
  SPEC-H64; no done claim without evidence; fast watch/hot-reload feedback is a dev aid,
  not acceptance evidence.

## 9. Open questions

> **Resolved 2026-12-16 (round 4):** questions 1-6 below — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

1. Exact AC contract schema and where it lives (`schemas/` or workshop slice config);
   Markdown-only first or schema-first?
2. Which UX/visual tooling is required: Playwright, visual judge, accessibility checker;
   screenshot baseline storage/retention; video duration/size bounds; threshold for visual
   diff; who judges critical UX and who records the reviewer note?
3. Calibration set ownership/size for JEV/System-2; how to avoid leaking test labels and
   how often to recalibrate; which models/providers are allowed for System-2.
4. How much formal/property testing in V1 vs V2 (TLA+/Lean/property-based) and which
   properties justify it (Lauren Tan: formal techniques complementary, not first gate).
5. Which performance thresholds are repo-wide vs per project; how to store benchmark
   environment and reject flaky measurements.
6. How docs recipes integrate OKF/Tucupi checks (frontmatter/verification/staleness)
   without breaking existing `docs/` conventions.

## 10. References

- [All Code Is Slop (Except Mine)](https://ai.engineer/talks/O_zcc6Xl12g-all-code-is-slop-except-mine),
  notes in [2026-12-16-lauren-tan-reference.md](../../../reports/2026-12-16-lauren-tan-reference.md):
  inverse trust pyramid, feature map/CLI to exercise features, statechart/visual
  verification, formal methods complementary, verification token share, do not automate
  a bad loop.
- [JEV-as-a-Judge: Accept When Confident, Escalate When Unsure](https://arxiv.org/html/2609.26550v6)
  (2026-09-29); [To Jev or Not to Jev](https://arxiv.org/html/2611.00505) (2026-10-31);
  [Braintrust evaluation](https://www.braintrust.dev/evals/jev-vs-gpt-eval-judges);
  [MLflow Jev judge](https://mlflow.org/blog/jev-llm-judge);
  [LangChain Jev agent evals](https://www.langchain.com/blog/jev-agent-evals-langsmith);
  [SREGym Jev-as-a-Judge](https://www.sregym.com/blog/jev-as-a-judge).
- [SpecStory: Definition of Done for coding agents](https://specstory.com/learning/verification/definition-of-done-for-coding-agents);
  [AI Agent Definition of Done](https://dev.to/jackm-singularity/ai-agent-definition-of-done-make-coding-agents-prove-the-task-is-complete-2ejm).
- [SPEC-H01](../../data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md) and
  [validator_rubric.md](../../../../templates/validator_rubric.md).
