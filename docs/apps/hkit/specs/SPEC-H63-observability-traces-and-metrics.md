---
type: Spec
id: SPEC-H63
title: "Observability, Traces and Success Metrics — Tool and Milestone Contract"
description: "Defines the trace/event model, span and attribute allowlist, signals and evaluations, the metric dictionary, success targets for every tool and milestone, and how metrics are collected, audited and promoted fail-closed."
rag_index: false
tags: [spec, observability, opentelemetry, traces, metrics, evaluation, milestones, adlc, workshop]
related:
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/specs/SPEC-H26-end-of-run-verify-gate.md
  - docs/specs/SPEC-H27-claude-llm-spans-and-agy-trace-id.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-web-research-addendum.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
horizon: V2
adrs: [ADR-H08, ADR-H09, ADR-H10, ADR-H11, ADR-H12]
status: active
delivery: partial
delivery_note: "T01-T02 only"
acs:
  AC-1: "One linked evidence model: every workshop/harness event carries trace_id and span_id when available; W3C context propagates orchestrator -> worker -> hkit; one trace per task attempt with intent/task/attempt correlation; existing agent.task, llm.call, tool.call, hkit.verify spans are preserved and mapped to OTel GenAI."
  AC-2: "Span attributes use an allowlist of IDs, counts, timing, tokens, statuses, hashes and repo-relative paths; no prompts/outputs/secrets/PII/Bronze content in spans; content lives in redacted artifacts referenced by hash; local-first export with opt-in backend."
  AC-3: "Explicit deterministic signals and implicit semantic issue signals are defined; semantic signals use binary issue definitions, cheap checks first, calibrated classifiers/judges and audited labels; agent self-diagnostics are evidence only; eval scopes span/multi-span/trajectory/session are defined."
  AC-4: "A versioned metric dictionary defines name, unit, formula, source, coverage rule, owner and guardrail for each harness/workshop/ADLC tool; RunMetrics.success_rate is separated into span_ok_rate vs task_success."
  AC-5: "Success targets exist per program milestone (MVP = dogfood-ready on this repo using its own harness/ADLC, V1 = full discussed vision, V2/Vn = measured improvements learned from use) and per workshop gate W0-W4; promotion requires mandatory metrics, sufficient coverage and zero guardrail breach."
  AC-6: "Collection is deterministic and reproducible: metrics derive from event log, receipts, OTLP JSONL and eval records with definition version and source digest; coverage below rule is insufficient_data; trace sampling and retention policies are specified."
  AC-7: "Evaluation results attach to traces/spans; failed traces can become redacted eval datasets; trace mining queries traces as external objects instead of loading whole long traces into context; score-gaming guardrails are defined."
  AC-8: "First-slice observability work is specified (O1-O4) and integrated into SPEC-H62 T2-T6/T7 without weakening hook latency or fail-closed decisions; no new service/dashboard required in W1."
  AC-9: "CI/CD, risk/review, auto-merge, post-merge, docs/drift and fast-feedback metrics are part of the dictionary and milestone gates per SPEC-H64/65/66; V1 includes a low-risk auto-merge pilot only after W2 + owner approval."
---

# SPEC-H63 — Observability, Traces and Success Metrics

> **Status:** Active. Accepted for MVP scope (2026-12-16, round 4). Companion to
> [ADR-H10](../../../adr/ADR-H10-observability-traces-and-metrics.md) (Proposed) and the
> [research report](../../../reports/2026-12-16-observability-and-metrics-research.md).
> Source talks: Raindrop, Arize, Microsoft and LangChain at AI Engineer 2026;
> OpenTelemetry GenAI conventions (Development status, November 2026).

## 1. Principles

1. **Traces show what happened; receipts prove quality.** Events and receipts are the
   authority for verification; OTel traces are the execution record. They are linked,
   never substituted for each other.
2. **Evidence over claims.** Every success metric comes from an immutable source
   (event log, receipt, verify verdict, OTLP span, eval record). Model self-reports are
   evidence, not ground truth, and never a safety boundary.
3. **Explicit signals first.** Deterministic checks and counters precede semantic
   classifiers. Add the minimum signal that answers a question; do not evaluate
   everything.
4. **OTel is transport; our schema is versioned.** Use OpenTelemetry/OTLP as the
   interchange layer. Because GenAI conventions are still Development and rename
   fields, map them through a repo-owned schema version.
5. **Content stays out of spans.** Spans are metadata; redacted artifacts are referenced
   by hash/ID.
6. **Local-first, opt-in export.** Default sinks are files in `.storage/`; sending to a
   collector/Jaeger/Phoenix/other backend is explicit.
7. **A target without a guardrail is unsafe.** Every outcome metric is paired with a
   cost/quality/security guardrail; targets cannot be edited by the agent that is being
   measured.

## 2. Trace and event model

### 2.1 Correlation IDs and context propagation

- Durable tables/events: `intent_id`, `spec_id`, `epic_id`, `task_id`, `run_id`,
  `attempt`, `event_id`; event records also store `trace_id`, `span_id`, `created_at`,
  `actor`, `payload_hash`.
- Orchestrator creates a W3C trace context per task attempt. It passes
  `TRACEPARENT`/`TRACESTATE` in the worker environment and across the `hkit` Port
  boundary. `hkit run wrap`/`agent.task` extracts the parent context as it does today.
- **One trace per task attempt.** Retries and repairs get a new trace and a span link
  to the previous attempt; intent-level correlation uses `workshop.intent_id` plus span
  links, not a single multi-day trace.
- Every event transition (state change, dispatch, receipt, escalation, human answer,
  dream proposal) records the current `trace_id`/`span_id` when one exists. A missing
  correlation is recorded as `null` and counted in coverage; it is not invented.
- Existing `orca.*`/`orcasess`/`orca.run_id` attributes and `.storage/harness/runs/<run>/
  trace.otlp.json` stay compatible; new workshop attributes are additive.

### 2.2 Span vocabulary

| Span name | Kind / owner | Key attributes (allowlist) |
|---|---|---|
| `workshop.intent` | INTERNAL / orchestrator | `workshop.intent_id`, `workshop.spec_id`, `workshop.autonomy_level`, `workshop.risk_class`, `workshop.repo`, `workshop.profile` |
| `workshop.task` | INTERNAL / orchestrator (root per attempt) | `workshop.task_id`, `workshop.intent_id`, `workshop.epic_id`, `workshop.run_id`, `workshop.attempt`, `workshop.role`, `workshop.model`, `workshop.profile`, `workshop.remainder_status` |
| `workshop.capability` | INTERNAL / capability API | `workshop.capability.name`, `.version`, `.scope` (`read`/`write`/`exec`), `.status`, `.result_bytes`, `.artifact_hash`, `.receipt_hash`, `.idempotency_key` |
| `workshop.code_mode` | INTERNAL / sandbox runner | `workshop.code_mode.runner`, `.script_hash`, `.capability_calls`, `.max_rss_mb`, `.wall_ms`, `.sandbox_profile` |
| `workshop.sandbox` | INTERNAL / sandbox host | `workshop.sandbox.profile`, `.cpu_ms`, `.memory_mb`, `.network` (bool), `.denied_events`; events `sandbox.launch`, `sandbox.denied`, `sandbox.timeout`, `sandbox.kill` |
| `workshop.escalation` | INTERNAL / escalation | `workshop.escalation.reason`, `.risk_class`, `.queue_depth`, `.packet_hash`, `.answer` (`resume`/`close`), `.time_to_answer_ms` |
| `workshop.state` | not a span (events/counters) | state transitions recorded in event log; aggregate metrics derive from them |
| `workshop.dream` | INTERNAL / dream role | `workshop.dream.mode` (`once`), `.events_read`, `.proposals`, `.proposal_status`, `.token_cost` |
| `agent.task` | existing hkit root | `orca.run_id`, `orca.worktree`, `orca.agent`, `orca.dispatch_id`, `gen_ai.system`, `gen_ai.request.model`, `hkit.version`; add `workshop.task_id` when launched by workshop |
| `llm.call` | existing inference span | existing GenAI attributes; add `workshop.role`, `gen_ai.operation.name`, token/cost fields |
| `tool.call` | existing tool span | `code.function`, `code.namespace`, `hkit.phase`, `hkit.tool.raw_name` (existing) |
| `hkit.verify` | existing verify span | `hkit.verdict`, `hkit.tests_run/passed/failed`, `hkit.receipt_hash` (existing) |
| `resource.profile` | existing ptop span | existing CPU/RSS/VRAM/allocation fields |

Model/provider mapping: treat `llm.call` as an inference/chat client span and
`tool.call` as `execute_tool`; map `agent.task`/`workshop.task` to the internal
`invoke_agent` form with `gen_ai.operation.name=invoke_agent`. Emit
`gen_ai.provider.name` when known and keep `gen_ai.system` as a coalesced legacy alias.
`gen_ai.agent.name`, `gen_ai.agent.version`, `gen_ai.tool.name`,
`gen_ai.evaluation.*` follow the GenAI conventions where they exist.

### 2.3 Attribute and content policy

Allowed in spans/events: opaque IDs, role, model, provider, profile, risk class, autonomy
level, status/verdict, counts, timings, token counts, cost, sizes, hashes, repo-relative
paths, boolean flags, error class/code.

Forbidden in spans/events: prompts, completions, raw transcript content, tool
stdout/stderr bodies, code snippets, secrets/tokens, env values, full absolute home
paths, Bronze data, customer/PII data.

Content artifacts: prompts/outputs/diffs/logs are stored only after
`hkit_data.medallion.redact_text` (via the `hkit-redact` capability), addressed by
content hash, with an explicit `workshop.artifact_hash` reference, not inline. Size and
count caps apply; artifacts are excluded from git.

### 2.4 Storage, export and retention (defaults, open to tuning)

- Traces: `.storage/orchestrator/traces/<intent>/<task>/<attempt>/trace.otlp.json` plus
  existing `.storage/harness/runs/<run_id>/trace.otlp.json`; optional collector sidecar
  (`scripts/start_otelcol.ts` pattern) forwards OTLP to Jaeger/Phoenix or another backend.
- Default local-only export: no network. External export requires an explicit profile
  switch and still uses redacted metadata/artifacts.
- Retention proposals: metadata traces and rollups 90 days; redacted content artifacts
  30 days; event log/receipts long-term (subject to storage budget); retention deletion
  is logged as an event. Final values are an owner decision (§9).

## 3. Signals and evaluations

### 3.1 Explicit signals (deterministic, always on)

| Family | Signals | Source |
|---|---|---|
| Reliability | tool error rate, timeout rate, failed command rate, retry/regeneration rate, worker crash count, loop-guard trips | `hook_events`, `tool.call`, supervisor events, event log |
| Latency | hook p50/p95, verify duration, task wall time, capability p50/p95, time-to-human | spans, receipts, event timestamps |
| Cost | input/output tokens, cache tokens, cost per task, tokens per verified task, verification share | `llm.call`, verdict, receipts |
| Quality gates | verify PASS/FAIL, tests run, zero-test runs, receipt integrity/tamper, hook denial count | receipts/verdicts/hook events |
| Safety/governance | sandbox denials/kills, secret-redaction count/leaks, scope violations, unapproved high-risk attempts, auto-merge outside allowed level | sandbox events, redaction/verify, event log |
| Flow | task state counts, escalation count, queue depth, attempts, review queue age | event log |

### 3.2 Semantic signals (implicit, opt-in, calibrated)

Use concrete issue definitions, not a generic 1–10 quality score:
- task_failure (incomplete/incorrect outcome vs acceptance criteria);
- wrong_tool_or_order (sequence/order caused failure — use trajectory view);
- misleading_claim (claimed done/verified without evidence);
- spec_gap/ambiguity (missing/contradictory requirement);
- workaround_or_unsafe_action (bypasses intended tool/guardrail);
- user_correction/frustration (owner corrections, repeats);
- capability_gap (requested action cannot be done with available capabilities).

Each signal definition records: version, binary question, source method (regex,
deterministic rule, classifier, judge, human label), model/prompt version, threshold,
and calibration set. Cheap regex/rules first. Classifiers/LLM judges require a labeled
golden set and measured agreement (target at least 85% agreement or κ ≥ 0.60 on the
calibration set; tune per signal). A judge is re-calibrated when its model/prompt
changes. Agent self-diagnostics may be collected via an optional report capability but
are not used as an independent safety boundary.

### 3.3 Evaluation scopes and attachment

Pick the smallest scope that answers the question:
- **span/service:** deterministic check or judge on one call (schema, redaction, error);
- **multi-span:** handoff correctness between worker/capability/tool;
- **trajectory:** ordered actions of a task attempt (tool order, retries, verification);
- **session/intent:** state across attempts, human answers and review.

Evaluation results are recorded as events/attributes with `gen_ai.evaluation.result`
(name, label/value, explanation, judge model/version, dataset version) and an evidence
link to the span/trace. Deterministic checks stay in `hkit`/workspace verification; LLM
judges never replace deterministic fail-closed gates. Failed traces become candidate
eval datasets only after redaction and owner-visible selection.

Adversarial checks: sandbox escape, network denial, secret/env access, scope violation,
prompt-injection in tool outputs and worktree escape are tested as adversarial probes
(red-team style), not only happy-path evals.

### 3.4 Trace mining and cost

The dream/retro role queries an indexed view of traces/events (IDs, time, tool/role,
status, error class, tokens, artifact hashes) and retrieves specific spans/artifacts on
demand. It must not load whole long traces into context. Every mining query records
token cost and the number of traces inspected; the default budget is bounded per run.
Open models may mine traces when a calibration check shows acceptable drift against the
reference judge; otherwise escalate to a stronger model.

## 4. Metric dictionary (authoritative names)

Every metric record: `name`, `unit`, `numerator`, `denominator`, `source`, `collection`,
`owner`, `coverage_rule`, `guardrail`, `definition_version`.

### 4.1 Harness (`hkit`) tools

| Tool / area | Success definition | Metric formula (source) | Target / guardrail |
|---|---|---|---|
| `hook pre/post/stop` | Correct allow/deny decisions without lost time | `hook_denial_precision` = sampled true denials / sampled denials; `hook_p95_ms`; `hook_bypass_attempts`; `false_positive_blocks` | p95 < 50 ms; 0 bypass/escape; false-positive blocks audited to 0 (sampling plan); never weaken fail-closed |
| `verify` | Deterministic PASS proves the change; failures are trustworthy | `verify_pass_rate` = PASS / runs; `first_attempt_verify_pass_rate`; `verify_duration_ms` p50/p95; `verify_cache_hit_rate`; `zero_test_runs`; `receipt_integrity` = valid receipts / receipts | receipt_integrity 100%; zero_test_runs 0; cache reuse never hides an edit; tests-run inventory sampled |
| `intel`/JIT | Useful context without token bloat | `context_tokens_per_turn`, `hint_delivery_rate`, `hint_usefulness` (owner/label sample), `intel_p95_ms` | p95 < 50 ms where hook-path; no token regression vs baseline |
| `route` | Correct pool/model choice at lower cost | `route_success_rate`, `cost_per_verified_task`, `fallback_rate`, `unverified_payg_attempts` | 0 unverified PAYG attempts; promotion only by measured A/B |
| `run wrap` / `run end` | Complete, correlated trace/verdict for every run | `trace_coverage` = runs with root span / runs; `span_completeness` = expected spans present / expected; `verdict_valid_rate` | `trace_coverage` ≥95% (all failures/escalations 100%; W1 success 100%); `span_completeness` 100% for supported hosts; missing spans fail-closed for promoting metrics |
| `hkit-mcp` / `ptop` / contract / layer verifiers / vision judge / tier-3 mutation | Useful, bounded, non-flaky tools | Not measured yet (explicit gap): add latency/token/precision/recall metrics in V1 before promoting; `bots` drift uses setup/drift metrics (SPEC-H64) | explicit `not_measured` reason; no success claim until instrumented |
| `curate` / `dream` | Proposals are evidence-backed and improve outcomes | `proposal_precision` = accepted proposals / tested proposals; `measured_improvement_cycles`; `core_edit_violations` | 0 core edits/auto-PRs; every applied change has a measured or marked-unmeasured result |
| `sandbox` / code-mode path | No escape, bounded resources, token savings | `sandbox_escape_count`, `sandbox_denial_test_pass_rate`, `code_mode_tokens_ratio`, `code_mode_task_success_delta` | escapes 0; denial tests 100%; keep code mode only if median tokens per verified task ≤ 0.70× single-call baseline and success within −5 pp |

### 4.2 Workshop/orchestrator tools

| Tool / area | Success definition | Metric formula (source) | Target / guardrail |
|---|---|---|---|
| State store / event log | Acknowledged work survives crash/restart | `lost_ack_events` = events acknowledged before crash but absent / acknowledged; `projection_lag_ms`; `redaction_leaks` | lost_ack_events 0; redaction_leaks 0; rebuild matches events |
| Task supervisor | Bounded execution, clean recovery | `task_worker_crash_count`, `restart_recovery_success`, `timeout_kill_success`, `attempt_cap_violations` | cap violations 0; timeout kills tested; no in-memory durable truth |
| Capability API / Port to hkit | Typed, scoped effects with receipts | `capability_receipt_coverage` = effects with receipt / effects; `capability_error_rate`; `scope_violation_count`; `orphan_process_count` | receipt coverage 100%; scope violations 0; orphan processes 0 |
| Code mode | Script saves tokens without losing success | `code_mode_tokens_ratio`, `code_mode_attempts`, `code_mode_success_delta`, `sandbox_policy_pass_rate` | keep only with ≤0.70 ratio and success delta ≥ −5 pp; otherwise drop (recorded decision) |
| Escalation / human queue | Right things reach the human with the needed evidence | `escalation_rate` = escalated tasks / tasks; `false_escalation_rate`; `escalation_packet_completeness` = required fields present / fields; `time_to_human_p50/p95`; `open_escalation_queue` | packet completeness 100%; ambiguous/incomplete specs escalate; queue bounded (5); thresholds tunable with recorded decisions |
| Dream / retro | Turns history into useful, safe proposals | `proposal_precision`, `proposals_per_100_events`, `mining_tokens_per_trace`, `proposal_revert_rate` | 0 core edits/PRs; proposals validated in A/B/shadow; budget bounded |

### 4.3 ADLC / process outcomes

| Metric | Formula (source) | Meaning / guardrail |
|---|---|---|
| `verified_change_rate` | merged PRs with a valid PASS receipt bound to commit / merged PRs (receipts + git) | Must be 100% for workspace-controlled merges |
| `task_success_rate` | tasks reaching `done` with valid receipt / tasks reaching terminal (done/failed/closed) (event log) | Separate from `span_ok_rate`; report cancelled separately |
| `regret_free_merge_rate` | merges with no revert and no follow-up fix within 14 days / merges (git + intent links) | Primary autonomy signal; pair with revert/follow-up rates |
| `revert_rate` / `follow_up_fix_rate` | reverts or follow-up fixes / merges over the same window | Guardrails; compare with human baseline |
| `rework_rate` | verify/review→running loops / tasks; review→implement cycles / PR (event log) | Higher rework means harness/context/process defect first |
| `review_queue_wait_p95` / `open_escalation_queue` | time from review/escalation created to human action; open count (event log) | Bounded queue; human is the bottleneck to observe |
| `spec_traceability` | merged changes linked to intent/spec/task + acceptance criteria / merged changes | 100% for workshop changes; missing link fails the PR contract |
| `decision_trace_completeness` | decisions/escalations with event + evidence hash + answer / total | 100%; decision traces are durable ADLC memory |
| `tokens_per_verified_task` / `verification_token_share` / `cost_per_verified_task` | tokens/cost allocated per task with valid receipt; verification tokens / total | Outcome paired with cost; no speedup claim without measurement |
| `model_eval` (per model × profile × role) | `pass@1`, `pass@repair`, attempts, tokens, time; `judge_agreement` vs gold labels | No model trust/promotion claim without measured eval; judge calibration required |
| `improvement_cycle_rate` | validated proposals applied and kept / attempts; recurrence drop of the targeted failure | Learning loop must show effect, not just activity |
| `risk_under_classification_rate` / `risk_class_accuracy` | critical/high labeled low / critical+high PRs; correct class / audited PRs | **0** under-classification; ≥95% accuracy on audited sample (SPEC-H65) |
| `ci_required_check_pass_rate` / `merge_queue_wait_p95` / `flaky_check_rate` | required-check success / runs; p95 queue wait; flips without code change / checks | no silent skip; 0 required flaky checks; owner-tunable latency (SPEC-H64) |
| `auto_merge_revert_rate` / `post_merge_failure_rate` / `time_to_revert` | reverted auto-merges / auto-merges; merges with failed main/revert/follow-up fix within 14 days / merges; merge to revert | ≤1% auto-merge revert (V1 pilot); compare with human baseline (SPEC-H64) |
| `docs_coverage_changed_behavior` / `docs_freshness_lag` / `open_drift_by_severity` | changed public behavior with updated docs / changed behavior; code change to doc update; open Tucupi drift | 100% coverage for public/contract changes; stale tracked with owner (SPEC-H65) |
| `time_to_first_signal_p95` / `watch_reload_noise_rate` | edit event (`edit.applied` from capability/tool span) to first signal event (`signal.emitted`: compile/type/lint/focused test) p95; spurious reload/error events | fast signal; watch/hot-reload is dev aid, never acceptance evidence (SPEC-H66 §3.2) |

## 5. Success by milestone

Owner milestone model (2026-12-16):

- **MVP — dogfood-ready:** the harness/ADLC is capable of implementing itself in this
  repo using its own harness/ADLC loop.
- **V1 — complete discussed vision:** finish everything defined in the design conversation
  (harness profiles, evolution loop, Elixir workshop, ADLC, code mode, dream, PR review
  and observability/evals).
- **V2, Vn — learned improvements:** ideas and improvements discovered by using the
  harness itself, each with a hypothesis, measured effect and guardrails.

Targets below are initial gates; after the first baseline the owner records calibrated
values. All targets are **starting values**, not claims. Promotion is fail-closed:
mandatory metrics at target, coverage sufficient, no guardrail breach.

### 5.1 Program milestones

| Milestone | Scope | Exit criteria (mandatory) | Guardrails |
|---|---|---|---|
| **MVP** | Design gate W0; first vertical slice W1 (SPEC-H62 T0–T7); observability O1–O3; SPEC-H64 C1 CI required checks; SPEC-H65 R1 deterministic risk floor (advisory); SPEC-H66 A1 recipes/DoD; one real dogfood intent/task on `agent-harness` run through the workshop itself | Lost acknowledged events = 0 after kill/restart; sandbox denial tests 100%; escalation packet completeness 100%; capability receipt coverage 100%; code-mode keep rule (≤0.70× tokens, success ≥ −5 pp) decided with evidence or dropped; T7 eval baseline recorded; demo trace has root + hkit child spans; a real intent→design→JUDGE→task→worker→verify→escalation→human merge on this repo has a valid receipt, trace, recorded human answer and human merge; `verified_change_rate` 100%; `trace_coverage` ≥95% and `span_completeness` 100%; fast-check first-signal events recorded | No auto-merge; critical/high work stays L1 with humans in MVP; no secrets/denials bypass; hook/verify decision unchanged; existing gates/tests pass |
| **V1** | Complete the design vision: SPEC-H59 (profiles/setup), SPEC-H60 (evolution loop), SPEC-H61 (orchestrator/ADLC boundary), SPEC-H62 (workshop runtime/code mode/dream), SPEC-H63 (observability/metrics/evals), SPEC-H64/65/66 (CI/CD/auto-merge/risk review/AC recipes) under W2 supervised loop | W2 targets met on the first 30 real intent tasks: `verified_change_rate` 100%; `regret_free_merge_rate` ≥ 95% (14-day window); `revert_rate` ≤ 2%; `task_success_rate` ≥ 70% or agreed baseline; `false_escalation_rate` ≤ 10%; `time_to_human` p95 ≤ 24 h; review queue ≤ 5 open; `spec_traceability` 100%; `decision_trace_completeness` 100%; ≥ 30 real Gold sessions with cost/verify telemetry; T7 eval per model × profile × role with judge calibration; all ADRs/specs accepted and open blocking questions closed; CI/CD required checks, risk-tiered review, setup/DoD and docs role working | Critical stays L1; high moves to L2 with human approval and never auto-merge; medium L2; queue pause works; no unapproved core edits; dream `--once`; low-risk L3 auto-merge pilot only after W2 targets + owner approval, with kill switch and ≥10% human audit; L4 disabled |
| **V2, V3, ... Vn** | One learned improvement per version, chosen from observed signals/traces/retro; examples: expand low-risk/medium auto-merge after W3 evidence, delegated scope (L4) after W4 evidence, model/profile promotion, new guardrail/skill, code-mode tuning, Elixir role splits, optional Tucupi integration | Each Vn has a written hypothesis, baseline metric, target, guardrail and experiment/A-B result; e.g. W3 expansion gate: ≥ 100 low-risk merges, `regret_free_merge_rate` ≥ 98%, `revert_rate` ≤ 1%, zero guardrail/security events, ≥ 10% human audit ≥ 95% agreement; W4: W3 targets held for two consecutive review periods and ≥ 300 merges, no defect escape above human baseline, independent audit, owner approval; otherwise reject/iterate | No target/guardrail/threshold self-edits; owner records promotion; no high/critical auto-merge; no unapproved irreversible action; each Vn reports coverage and cost |

### 5.2 Workshop readiness gates (mapping)

| Gate | Milestone where required | Mandatory checks |
|---|---|---|
| **W0 Design** | pre-MVP | Design set accepted by owner; validation worker has no blocking issue; open questions listed; no code/physical `projects/` move yet |
| **W1 First slice** | MVP | SPEC-H62 T0–T7 + O1–O3 exit criteria; one real dogfood task in this repo; no auto-merge |
| **W2 Supervised loop (L2)** | V1 | First 30 real intent tasks meet the V1 targets above; humans merge; no auto-merge |
| **W3 Auto-merge low-risk (L3)** | V1 pilot after W2 + owner approval; V2 expansion | V1 pilot: W2 targets met, owner approval, pre-approved low-risk classes, kill switch, ≥10% audit; V2 expansion: ≥ 100 low-risk merges and W3 targets; high risk always human |
| **W4 Delegated (L4)** | later Vn | W4 evidence above; explicit owner approval; audit retained |

### 5.3 Earlier hkit horizon criteria folded into the program milestones

| Earlier horizon (`VISION_AND_MVP.md`) | Folded into | Observability/metrics criterion | Source |
|---|---|---|---|
| **MVP-0** | MVP | 0 canary secret leaks; 100% cited `alti` findings; metric dictionary/version installed before V1 | Medallion receipt/verify, evidence conventions |
| **MVP-1** | MVP | ≥ 3 real PRs dogfooded; hook p95 < 50 ms; 0 false-positive blocks; trace coverage 100% for `tool.call`/`hkit.verify`; receipt_integrity 100% | hook events, receipts, OTLP |
| **V1 slices** | V1 | ≥ 30 real Gold sessions with cost & verification telemetry (`tokens_per_change`, verify PASS rate, cache hit, verify duration) | Gold/verdict/traces |
| **V2 self-improvement** | V2/Vn | ≥ 2 measured improvement cycles; ≥ 200 labeled `routing_outcomes`; proposal precision/improvement recorded; no auto-merge outside policy | E4/E1 reports, judge/route outcomes |
| **Visão Ideal** | V1 baseline, sustained in V2+ | Sustained reduction in `tokens_per_change` and defect escape rate, with coverage reported | longitudinal rollups |
| **E5** | V1/V2 | Turn-1 overhead ≤ 400 tok; `active_tokens` ≤ baseline; ≥ 90% skill recall; p95 < 50 ms; ≥ 5% defect-escape drop without rework regression | MCP/A-B receipts, eval runs |

`span_ok_rate` may be reported as diagnostic only; it does not replace any of these
outcomes. Existing metric names in `RunMetrics` remain until the schema migration (O3)
with an explicit alias window.

## 6. Measurement and collection

### 6.1 Sources and projection

- Immutable sources: event log (`state.db`), receipts (`latest.json`/`history.jsonl`),
  verify verdicts, hook events, OTLP JSONL, sandbox events, eval records, git facts.
- Deterministic projection (same code path as state rebuild) computes metric samples and
  rollups; a dashboard/collector is optional and never the source of truth.
- Each aggregate record stores `metric_definition_version`, `window_start/end`,
  `numerator`, `denominator`, `value`, `coverage`, `source_digest`, `computed_at`.
- Coverage rule: if coverage of the required source is below the metric's threshold
  (default 95%), the result is `insufficient_data` and blocks promotion; missing data is
  never silently treated as success.
- `source_digest` lets a verifier recompute the same number from immutable inputs; manual
  adjustments are recorded as events with reason and actor.

### 6.2 Collection cadence and audits

- Deterministic counters and receipt integrity: at every event/run, continuous.
- Rollup reports: per task, per intent, daily and per milestone window.
- Human audits: weekly sample of hook denials, escalations and merges (small fixed sample
  or all if below sample size); record labels/decisions as events. Judge agreement is
  re-checked when the model/prompt changes.
- Sampling: W1 100% metadata traces; later keep 100% for failures/escalations and a
  configurable sample (default 20%) for successful low-risk traces, never below 10%; the
  sample rate/seed is part of the metric definition. Deterministic metrics and receipts
  are never sampled.
- Alerts are optional in W1; when added, alert on explicit signals (error rate, queue
  age, hook latency, verify failure spike) with a linked trace/event, not on a raw score.

### 6.3 Privacy, redaction and retention

- Redact before span/artifact/event persistence with the existing Silver redaction
  (`redact_text`); canaries are tested before any export.
- Artifacts are content-addressed, capped, and excluded from git; retention defaults are
  in §2.4 and are cleaned by a deterministic job that records what was deleted.
- External backends (Jaeger/Phoenix/OTLP collector) are opt-in; verify export contains no
  secret/PII canary before enabling.

## 7. First-slice observability work (O1–O4)

| ID | Slice | Scope | Acceptance |
|---|---|---|---|
| **O1** | Trace/event contract | Versioned attribute schema and span helpers; event log `trace_id`/`span_id` fields; context propagation through Port/env; map existing spans to OTel GenAI names internally | Schema fixture tests; a synthetic intent→task→worker trace has linked IDs; no forbidden content attributes |
| **O2** | Workshop instrumentation | Add `workshop.intent/task/capability/code_mode/sandbox/escalation/dream` spans and sandbox events; attach `agent.task`/`hkit.verify` children in the T6 demo | Demo trace contains required spans; redaction canary test passes; missing correlation counted in coverage |
| **O3** | Metric projection | Metric dictionary in code/config, deterministic rollup from events/receipts/spans; split `span_ok_rate` from `task_success_rate`; coverage/source digest | Recomputed rollup matches fixture; coverage below rule reports `insufficient_data`; no self-reported success |
| **O4** | Signals/evals and calibration | Binary issue definitions for task failure/unsafe workaround/spec gap; first deterministic signals; one calibrated judge or classifier only if needed; failed-trace dataset path; adversarial sandbox tests | Golden-set agreement measured and recorded; judge/app classifier disable fails closed to deterministic checks; adversarial probes pass |

O1–O2 are part of SPEC-H62 T2–T6/T7; O3–O4 can start after the demo and are required
before V1 (W2). No new service or dashboard is built in MVP/W1.

## 8. Verification (to run at MVP/W1 and V1/W2)

1. Run the T6 demo with `HKIT_OTEL_JSONL`/workshop sync; inspect the trace tree for
   `workshop.task` → `workshop.capability`/`agent.task` → `tool.call`/`hkit.verify`.
2. Kill the orchestrator mid-task; restart; verify 0 lost acknowledged events and a
   recovery event with the same `task_id`/new attempt.
3. Run sandbox escape/network/env-secret denial probes; all must be denied and counted.
4. Recompute a metric sample from its `source_digest`; corrupt the source and confirm
   `insufficient_data`/failure rather than success.
5. Run the T7 eval baseline per model × profile × role; record pass@1/pass@repair/tokens/
   time and judge agreement; confirm no auto-merge.

## 9. Open questions

> **Resolved 2026-12-16 (round 4):** questions 1-7 below — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

1. Default user-facing backend: local JSONL only first, or Jaeger/Phoenix in W1? Where
   do dashboards live if the owner wants one? (Proposal: local JSONL + optional collector
   in W2; no dashboard requirement in W1.)
2. Adopt OpenInference on top of OTel, or keep the repo-owned OTel GenAI mapping? (Proposal:
   keep OTel + mapping; OpenInference optional for Phoenix users.)
3. Exact V1/V2/Vn (W2/W3/W4) numeric targets after the MVP baseline; who owns the
   review/audit calendar and sample sizes?
4. Retention defaults (90/30 days), encryption/backups, and where redacted artifacts may
   be exported (owner decision).
5. Semantic judge/model/provider selection and budget; calibration set size and label
   ownership.
6. Migration of `RunMetrics.success_rate` to `span_ok_rate` plus new task success: schema
   version bump and alias window.
7. Alert thresholds/owners and whether the daily Orca scout bot (Q13 in the previous
   report) should include observability signals or stay separate.
