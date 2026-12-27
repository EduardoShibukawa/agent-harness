# North Star

## Objective

Build a system that improves software quality, process, and cost over time.
The system measures what it does, learns from its own traces, and ships
verifiable changes at low cost.

Bounds: "improves" means a recurring defect disappears from traces OR verified
changes per dollar goes up. "Low cost" means each change is measured in
tokens and dollars and reported before merge.

## Principles

1. **Measure first.** Every change carries a cost (tokens, dollars) and an
   effect (did the defect disappear from traces?). No measurement, no merge.
2. **Deterministic guardrails.** Complexity, cohesion, dependencies, lint,
   format, logic tests, and architecture tests block slop before review.
   Prose is not a guardrail.
3. **No comments in code.** Code is self-explanatory. A comment is a pointer
   or an invariant, nothing more. Docs are generated views, not files agents
   read directly.

## What does not enter the MVP

MVP boundary: the smallest set that proves "verified changes per dollar goes
up" and "a recurring defect disappears from traces."

In (MVP):
- run_record + counterfactual verification.
- Verification gate (hkit verify).
- Cost per attempt (tokens, dollars).
- OpenTelemetry export to Datadog.
- Deterministic guardrails (lint, fmt, complexity, contract, layers).

Out (post-MVP):
- Engine port (comes later).
- Autoresearch, judge, medallion (comes after core proves itself).
- Elixir orchestration (comes after Rust core is stable).
- Plugin system in-process. Extension is by data (schema/template/config)
  and by external process (CLI + JSON). Lua embedded when data needs `if`.

## Success metric

- "A recurring defect disappeared from traces" OR
- "Verified changes per dollar went up."

Metrics are measured separately (not aggregated). Each is computed
independently. A milestone passes if at least one improves and none
regresses.

Operational thresholds:
- Defect recurrence rate < 5% (baseline measured before milestone).
  Algorithm: defects recurring in window / total runs in window.
  Window: 7 days or 10 runs, whichever comes first (min 3 runs).
  Baseline protocol: measure before milestone, compare after.
  Proof: `hkit intel --diff --jit --repo .` counts recurring defects.
- Verified changes per dollar > baseline * 1.10 (10% increase).
  Algorithm: verified changes / total dollars. Window: 7 days.
  Baseline protocol: measure before milestone, compare after.
  Proof: `hkit run-record list --json` + `pricing.py` cost calculation.
- Cost per attempt < $0.10 for simple tasks.
  Algorithm: cost_usd from pricing table. Window: per run.
  Proof: `hkit run-record show <id> --json` field `cost_usd`.
- Optional aggregated metric: verified quality per dollar =
  (verified changes - recurring defects) / total dollars. Window: 7 days.
- Metrics measured before and after each milestone. A milestone passes
  only if at least one metric improves and none regresses.
  Counterfactual baseline: run_record captures pre-change state. After
  change, verify compares against baseline. If no improvement, milestone
  is blocked.
  Counterfactual semantics:
  - IMPROVED: new verdict passes and old verdict failed.
  - REGRESSED: new verdict fails and old verdict passed.
  - UNCHANGED: both pass or both fail.
  Cost semantics: cost_usd = (tokens_in * input_price + tokens_out *
  output_price) / 1e6. Prices from model_pricing.json (LiteLLM).
  Proof: before/after comparison in `hkit verify --diff --ratchet`.

## Chain

```
Vision (north star)
  -> Milestone (clear objective + verifiable + CI/CD artifact + version)
    -> Spec (feature with fixed objective + verifiable PR + artifacts)
      -> Task (smallest possible + fast feedback + deterministic tests)
        -> Judge (rubric PASS/FAIL + gaps)
        -> Verifier (acceptance evidence + receipt)
```
A task is done only when Judge passes and Verifier produces evidence.

## Milestone rules

- Each milestone has a clear, verifiable objective linked to one success
  metric above.
- Each milestone produces a CI/CD artifact and a version (alpha, beta, 1.0).
- Milestone failure becomes a fix task directly, not a spec.
- Milestone passes when: metric improved AND no regression AND artifact
  produced.

## Spec rules

- Fixed objective and verifiable acceptance with thresholds.
- PR with explanation of intent and what was done.
- Generates artifacts for review, audit, and future agent use.
- Runs the verifiable part (not only the fast part).
- If the verifiable part fails, creates a fix task.

## Task rules

- Smallest possible change.
- Fast feedback (seconds, not minutes).
- Deterministic tests only: logic tests, architecture tests, lint, fmt.
- Does not break all unit tests when one field changes.
- Task failure = tests did not pass. Executor fixes with fast feedback.

## Failure flow

- Task fails -> executor fixes with fast feedback (max 3 retries).
- Spec fails on verifiable part -> fix task created, assigned to executor.
- Milestone fails -> fix task created directly (not spec).
- If fix task fails 3 times -> escalate to owner (spec-level review).
- Fix task owner: executor (automatic) or owner (after 3 retries).
- Retry limit: 3 automatic attempts, each with feedback.
  Retry 1: executor fixes with fast feedback (unit test + lint).
  Retry 2: executor fixes with integration test + ratchet check.
  Retry 3: executor fixes with full verification gate (E2E + contract).
  Each retry: executor receives failure context (error, test, file, line).
  Retry count is tracked in run_record (field: retry_count).
- Escalation: after 3 failures, create GitHub issue and notify owner.
- Terminal: if owner does not respond in 7 days, milestone is blocked.
- Executor assignment: fix task assigned to executor via run_record dispatch.
- Notification: GitHub issue created with label `needs-owner`.
- Proof: `hkit run-record list --status failed` shows retry count.

## CI/CD

- Harness defines what to run (mise). CI executes.
- verify -> GitHub issue -> spec -> PR.
- Git flow does not change. Same flow for open source later.
- All metrics operate in ratchet mode on diff: no regression allowed,
  no requirement to fix legacy.
- Harness and CI are separate: harness is the source of truth for what to
  run; CI is the executor. CI calls mise tasks.

## Enforcement (portability/docs/config boundaries)

- Config schema: `.harness/config.yaml` (repo-level) validated by JSON Schema in CI.
  Per-app override: `.harness/<app>/config.yaml` takes precedence over repo-level.
  Legacy fallback: `harness.yaml` at repo root (deprecated).
- Docs drift: CI fails if docs do not match generated output.
- Stack boundaries: each pack (rust.json, python.json, etc.) defines its
  guardrails. No cross-stack leakage.
- Pack-level enforcement: each pack defines its guardrails, thresholds, and
  native linter config. CI validates pack schema. Each pack must declare:
  language, linter, guardrails list, thresholds, metric applicability table.
- Enforcement mode: ratchet on diff (no regression, no legacy fix required).
- Proof: `hkit verify --diff --ratchet --layer all` runs all packs.

## Configurable per project

- Config schema: `.harness/config.yaml` (repo-level) validated by JSON Schema.
  Per-app override: `.harness/<app>/config.yaml` takes precedence over repo-level.
- Thresholds (Ce <= 7, DIT <= 1, complexity limits) are configurable per
  project via `.harness/config.yaml`.
- Allowlists (packages, modules) are configurable per project.
- Ratchet baseline is per project.
- Which guardrails are active is configurable per project.
- Security rules (taint, secrets, unsafe) are NOT configurable. They are
  fixed.

## Hints and skills

- Each violated metric generates a deterministic hint (not LLM): the metric
  name, the measured value, the threshold, and a suggested fix.
- Hints reference design patterns and best practices (e.g., "apply Repository
  pattern", "use dependency injection", "split into two modules").
- Exact fix mapping (metric -> design pattern):
  LCOM4 > 1 -> "Split module into N cohesive parts (SRP)"
  Ce > 7 -> "Extract dependency X to a port (DIP)"
  I_origin < I_destination -> "Invert dependency direction (DIP)"
  DIT > 1 -> "Replace inheritance with composition"
  Demeter > 1 -> "Introduce intermediate method (Law of Demeter)"
  Cyclomatic > threshold -> "Extract method for branch (Extract Method)"
  Taint > 0 -> "Add sanitizer before sink (Input Validation)"
  Secret entropy > 4.5 -> "Move secret to env/vault (Secrets Management)"
  Unsafe/eval/CORS > 0 -> "Add // SAFETY: tag or remove (Safety Pattern)"
  Supply chain -> "Add to allowlist or use existing (Dependency Management)"
  Max lines > 300 -> "Split by responsibility (Single Responsibility)"
  Nesting > 3 -> "Use guard clauses (Early Return)"
  Arity > 3 -> "Use options struct (Parameter Object)"
  Generic name -> "Rename to reveal intent (Meaningful Names)"
- Hints are suggestions, not blockers. The metric is the blocker.
- Skills (hkit skills) can provide deeper guidance when a hint is triggered.

## Non-functional requirements and trade-offs

- Non-functional requirements (NFRs) are first-class: latency, cost,
  reliability, observability, security. They are measured, not assumed.
- Trade-offs between milestones are explicit: each milestone declares
  which NFRs it improves and which it may degrade (with mitigation).
- Observability levels (choose per milestone risk):
  Basic: structured logs + cost per run (MVP).
  Intermediate: traces + spans + dashboards (V1).
  Advanced: alerting + SLOs + anomaly detection (V2).
- Cost vs complexity trade-off: start with cheapest option that meets
  the NFR. Upgrade when measured data shows need (not before).
- Each milestone must state: "NFRs improved: X. NFRs degraded: Y.
  Mitigation: Z."

## Carried over from current repos

From agent-harness (hkit):
- run_record + counterfactual verification.
- Verification gate (hkit verify).
- Cost per attempt (tokens, dollars).
- OpenTelemetry export.
- Complexity, contract, layers checks.

From llm-homelab:
- Paired bench (A/A calibration, min_gain).
- Gate with 8 checks.
- Program.md with calibrated thresholds.

## Observability

- OpenTelemetry from day one.
- Export to Datadog (student pack).
- Cost per task measured from day one.
- Attribution: each trace links to run_record_id, task_id, spec_id.
- Trace fields: tokens_in, tokens_out, cached_tokens, reasoning_tokens,
  cost_usd, latency_s, model, provider, verdict.
- Cost formula: cost_usd = (tokens_in * input_price + tokens_out * output_price
  + cached_tokens * cached_price + reasoning_tokens * reasoning_price) / 1e6.
  Prices from model_pricing.json (LiteLLM).
- Cost source: model_pricing.json (fetched from LiteLLM). Auto-calculated
  when tokens and model are provided.

## Guardrails (deterministic, ratchet on diff)

Architecture and coupling (Chidamber & Kemerer, Martin):
- LCOM4 == 1 per module (block if >= 2).
- Fan-out (Ce) <= 7 per file/module.
- Instability I = Ce/(Ca+Ce). Block if I_origin < I_destination.
- Depth of inheritance (DIT) <= 1 (force composition).
- Demeter violations: max 1 level of chained external access.

Security (taint and static):
- Taint analysis: external input must not reach dangerous sink without
  sanitizer (Semgrep/CodeQL/Opengrep).
- Supply chain: block changes to dependency files unless package is in
  allowlist and passes audit (cargo-deny, osv-scanner).
- Secret detection: gitleaks/trufflehog blocks strings with entropy > 4.5
  bits near credential variables.
- Unsafe/eval/CORS: count must be 0 in diff without explicit review tag
  (// SAFETY: ...).

Three layers (fast, milliseconds to seconds):
1. AST and structural rules (ast-grep/Semgrep/tree-sitter): DIT, Demeter,
   unsafe/eval blocking, unwrap/@ts-ignore blocking, composition rules.
2. Dependency graph (cargo-modules/dependency-cruiser/ArchUnit): 0 cycles,
   stability direction, Fan-out limit.
3. Cohesion, complexity, security (rust-code-analysis/lizard + osv-scanner +
   gitleaks): cyclomatic/cognitive complexity, LCOM4, secret entropy,
   dependency integrity.

## Docs policy

- No comments in code (pointer or invariant only).
- Two doc types: authored and generated.
- Authored docs: vision, spec, ADR, tasks. Maintained by humans. Live in repo.
- Spec/task format: YAML (structured, machine-readable). Not Markdown.
  Rationale: YAML is parseable by agents and CI without LLM interpretation.
  Horizon: future (V1+). MVP keeps current Markdown specs/tasks.
- Generated docs: reference, API, status. Produced by `hkit docs`. Views.
- Agents access all docs via CLI (`hkit docs`). Authored docs are also
  readable as files (they are source of truth). Generated docs are views.
- No tension: authored = source of truth for intent; generated = views of code.
- Source of truth: code + schema for generated; humans for authored.
- Code traceability: tags in code (`// @spec: SPEC-H81`, `// @task: T01`)
  link implementation to spec/task. No separate doc required.
- Literature references: Ousterhout (Philosophy of Software Design),
  Google eng-practices, DORA metrics, Clean Code (Martin),
  Refactoring (Fowler).
- Generation workflow: `hkit docs` generates views from code and schema.
- Enforcement: CI checks that docs match generated output (drift = fail).
  Step 1: `hkit docs --check` exits 1 on drift.
  Step 2: `hkit docs --write` regenerates.
  Step 3: CI runs step 1 on every PR.
  Step 4: If drift, PR is blocked until step 2 is run and committed.
- Reproducible contract: `hkit docs --check` exits 1 on drift; `hkit docs
  --write` regenerates. Both use the same deterministic pipeline.
- Proof: `hkit docs --check` exits 0 on clean tree.
- Agents access generated docs via CLI. Authored docs are also readable as files.
- Comment exception: only `// SAFETY:`, `// INVARIANT:`, or `// TODO:` with
  issue link. All other comments are blocked by lint.

## Architecture for AI

- Vertical slices over hexagonal. IA works better with self-contained files.
  Hexagonal requires understanding multiple layers simultaneously.
- Each slice contains domain, port, and adapter in one place.
- Operational detail: each slice is one file (or one directory with
  <= 3 files). Fan-out <= 3 cross-file dependencies per slice.
  Domain logic is pure (no I/O). Port is a trait/interface. Adapter
  implements the port with I/O.
- Reduces fan-out naturally (fewer cross-file dependencies).
- Slice size: <= 300 diff lines. Useful alone (single worker).

## File size guardrails (AI-optimized)

- Sweet spot: 100-250 lines per file (fits in one agent read).
- Attention zone: 300-500 lines (acceptable for cohesive modules).
- Degradation zone: > 500 lines (agent reads in slices, hallucination risk).
- Test files: up to 400-600 lines (test cases are independent).
- Data/schema/mock files: isolated regardless of line count.
- Refactoring rule: max-lines = 300 (agent splits by responsibility).
- Cohesion over micro-files: prefer 1 file of 220 lines with full feature
  logic over 8 files of 30 lines spread across layers.
- Existing ceiling: <= 750 lines (CONVENTIONS.md invariant 4).

## Readability guardrails (deterministic, no comments)

- Identifier entropy: block generic names (data, info, result, temp, obj,
  item, res, val) in scopes > 5 lines. Min 3 chars (except i, j, k, id,
  ok, tx, db).
- Max nesting depth: <= 3 levels per function (early returns preferred).
- Effective SLOC per function: <= 30 lines (blank and comment lines ignored).
- Variable live range: <= 15 lines between declaration and last use.
- Arity: <= 3 parameters (above that, use an options struct). No positional
  boolean flags.
- Magic literals: 0 unnamed numbers/strings outside named constants
  (except 0, 1, -1).
- Anti-slop comment rules:
  - Block comments inside function bodies (extract to named function).
  - Block echo comments (Jaccard similarity > 0.45 with next code line).
  - Allow only: `// SAFETY:`, `// INVARIANT:`, `// WORKAROUND: <link>`,
    and public API doc comments (`///`, `/**`).
- Native linters: Clippy (Rust), Biome (TS/JS), Credo (Elixir).
- Custom AST audit: tree-sitter multi-language evaluator (Rust binary).
- Ratchet mode on diff only (no legacy fix required).

## Test layers (division of scope)

| Type | Scope | Artifacts | When |
|------|-------|-----------|------|
| Unit | Isolated logic | assertions, coverage | every change |
| Integration | Modules together | assertions, traces | every change |
| Contract | Service boundary | schema, types, agreement | boundary change |
| E2E (verify) | Full user flow | screenshots, logs, traces, coverage | acceptance |
| Performance | Latency/throughput under load | latency, throughput, resources | perf change |
| Formal | Mathematical proof | proof, receipt | advanced (not MVP) |
| Smoke | System alive after deploy | health check | after deploy |
| Visual regression | Rendered output vs reference | screenshot diff | UI change |
| Mutation | Test quality (mutation score) | mutation report | opt-in |
| Property/Fuzz | Cases nobody thought of | counterexamples | parsers, logic |
| Security | Vulnerabilities | scan report | every change |
| Acceptance | Ready for deploy (UAT) | verdict, evidence | before release |

Each layer has its own objective. Software engineering base does not change.
Guardrails apply to all layers.

## Formal verification (advanced, not MVP)

- Rust: Kani (model checking), Verus (SMT), Creusot (deductive).
- Python: CrossHair (symbolic execution), Hypothesis (property-based).
- TypeScript: type system + Z3 bindings.
- Elixir: no formal verification. Dialyzer (types) + Credo (lint) +
  PropEr (property-based). Verification is via types + tests.
- Rattle (Anthropic) is research preview: formal verification to machine bytes.
- Formal verification is a horizon, not a requirement. Existing tools
  (cargo, clippy, mypy, tsc, dialyzer) are the baseline.

## Test guardrails

- Tests are code. Same quality rules apply.
- No skip or ignore without issue link.
- No tests that only change a field (test logic, not data).
- Coverage of logic (branches), not lines (min 80% branch coverage).
- No vacuous tests (assert!(true), empty bodies).
- Each test must fail if the logic it covers breaks.

## Verify artifacts

verify (E2E) generates evidence:
- Screenshots (UI).
- Performance report (latency, throughput).
- Input and output contract (schema, types).
- Logs and traces.
- Coverage report.
- Artifacts are evidence for review and audit.

## Stack-agnostic

- Guardrails via AST (tree-sitter) work for any language.
- Coupling metrics (LCOM4, Ce, DIT, Instability) are universal concepts.
  Some metrics (e.g., LCOM4) may not apply to all languages. Packs define
  which metrics apply per stack.
- Thresholds are configurable per project.
- Security rules (taint, secrets, unsafe) are universal and not configurable.
- The harness supports Rust, Python, TypeScript, Elixir (dogfood stacks)
  plus infra stacks: Terraform, Docker, Kubernetes (via packs).
  Other languages are supported via packs (extensible, not built-in).
- Packs define guardrails per stack. Universal AST rules are shared.
- Universal claims (limited): tree-sitter AST rules (nesting, arity, magic
  literals, variable span) work for any language with a grammar. Coupling
  metrics (LCOM4, Ce, DIT) are universal concepts but may not apply to all
  languages (e.g., LCOM4 needs classes). Claims are limited to languages
  with tree-sitter grammars and packs.
- Tooling caveats: native linters (Clippy, Biome, Credo) are stack-specific.
  Custom AST audit (Rust binary) works for any language with a tree-sitter
  grammar. Not all languages have full grammar coverage.
- Bootstrap skill: `hkit bootstrap` guides the user to create a harness for
  a new stack. It asks: language, linter, CI/CD, architecture preference.
  For infra stacks (Terraform, Docker, Kubernetes) it asks about state
  backend, plan/apply gates, image scanning, and manifest validation.
  It proposes guardrails with trade-offs and references (Ousterhout,
  Google eng-practices, DORA). It generates a pack and validates it.
- Metric applicability by stack:
  | Metric | Rust | Python | TS | Elixir |
  | LCOM4 | yes | yes | yes | no |
  | Ce (coupling) | yes | yes | yes | yes |
  | DIT | yes | yes | yes | yes |
  | Taint | yes | yes | yes | yes |
  | Secret entropy | yes | yes | yes | yes |
  | Nesting depth | yes | yes | yes | yes |
  | Arity | yes | yes | yes | yes |
- Note: agnostic is the direction. Current reality (CI/CD, deploy, infra,
  processes) is specific and handled as such.

## Verification

- Fail-closed: invalid config, format drift, 0 tests, tampered receipt,
  ETL mismatch, or stale blake3 tree exits 2/1.
- AGY JSON returns exit 0 (deny/continue).
- Verification combines deterministic and qualitative metrics.
  Deterministic: thresholds, acceptance criteria, test results, ratchet.
  Qualitative: judge LLM evaluation against rubric.
  Best of both: deterministic metrics are the gate; qualitative metrics
  provide context and improvement suggestions.

## References

- Detailed version: `docs/vision/north-star-detail.md`.
- Conversation transcript: agentsview session
  `freebuff:melusine:2026-12-27T08-23-30.247Z`
  (web: http://127.0.0.1:8080/sessions/freebuff/melusine:2026-12-27T08-23-30.247Z)