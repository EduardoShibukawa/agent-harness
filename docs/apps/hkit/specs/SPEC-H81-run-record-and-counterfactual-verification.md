---
type: Spec
id: SPEC-H81
title: "Run Record, Counterfactual Verification and Cost Tracking"
description: "Defines the run_record/1 schema, counterfactual re-execution against baseline, cost tracking per provider, and 10 canonical tasks for benchmarking. Replaces the 'replay 100%' idea with before/after comparison."
rag_index: false
tags: [spec, run-record, verification, cost, counterfactual, benchmark]
related:
  - docs/vision/control-plane.md
  - schemas/run_record.schema.json
  - data-ml/model_pricing.json
created: 2026-12-27T00:00:00Z
updated: 2026-12-27T00:00:00Z
horizon: MVP
status: active
delivery: verified
---

# SPEC-H81 — Run Record, Counterfactual Verification and Cost Tracking

## 1. Why

The harness lacks a single artifact that ties a task to its acceptance, cost, and effect. Without it, we cannot answer: "did the defect disappear from the traces?" or "how many changes were verified per dollar?"

## 2. Scope

### In
- `run_record/1` schema (already in `schemas/run_record.schema.json`).
- `hkit run-record` CLI command (write one record per run).
- Cost auto-calculation from `data-ml/model_pricing.json`.
- Counterfactual verification: re-execute acceptance against baseline, compare verdict.
- `parent_record_id` linking before/after.
- 10 canonical tasks for stable benchmarking.

### Out
- Mongo/remote storage (trigger: ~1M records or multi-writer).
- Replay determinism (impossible; use counterfactual instead).
- KV cache as a pillar (optimization only).

## 3. Done when

Counterfactual semantics:
- IMPROVED: new verdict passes and old verdict failed.
- REGRESSED: new verdict fails and old verdict passed.
- UNCHANGED: both pass or both fail.
- Cost semantics: cost_usd = (tokens_in * input_price + tokens_out * output_price
  + cached_tokens * cached_price + reasoning_tokens * reasoning_price) / 1e6.
  Prices from model_pricing.json (LiteLLM).

- [ ] **AC-1** `hkit run-record --repo . --acceptance "cargo fmt --all -- --check"` writes a valid `run_record/1` JSON to `.storage/evidence/`.
- [ ] **AC-2** Cost is auto-calculated when `--model` and `--tokens-in`/`--tokens-out` are provided.
- [ ] **AC-3** `hkit run-record --compare <baseline_record>` re-executes acceptance and reports IMPROVED/REGRESSED/UNCHANGED.
- [ ] **AC-4** `parent_record_id` links before/after records.
- [ ] **AC-5** 10 canonical tasks exist in `experiments/canonical_tasks/` with hidden verifiers.
- [ ] **AC-6** Each canonical task has a run_record with verdict, cost, and parent link.
- [ ] **BC-1** Run with cache off still passes (cache is optimization, not pillar).
- [ ] **AC-7** Failure ownership: executor retries 3 times (fix task with quick feedback), then escalates to owner. Owner notified. Task blocked after 7 days without progress.
- [ ] **AC-8** Portability/docs/config: `hkit verify --diff --ratchet --layer all` runs all packs. Schema validation passes. Docs drift check passes. Per-app override merges with repo-level.

## 3.1. Acceptance thresholds

| AC | Threshold | Baseline | Proof required |
|----|-----------|----------|----------------|
| AC-1 | valid run_record/1 JSON | none | schema validation passes |
| AC-2 | cost_usd > 0 when model+tokens provided | 0.0 | usd > 0 assertion |
| AC-3 | IMPROVED on fix, REGRESSED on break | baseline record | before/after comparison |
| AC-4 | parent_record_id set and resolvable | none | field present and valid UUID |
| AC-5 | 10 tasks with hidden verifiers | 0 tasks | count == 10 |
| AC-6 | each task has verdict + cost + parent | none | all fields present |
| BC-1 | passes with cache off | pass with cache on | same verdict |
| AC-7 | 3 retries then escalate | 0 retries | retry count == 3, escalation logged |
| AC-8 | all packs pass, schema valid, no drift | baseline | exit code 0, drift == 0 |

## 4. Verifier

```sh
# AC-1
hkit run-record --repo . --acceptance "cargo fmt --all -- --check" --out .storage/evidence/r.json && python3 -c "import json; d=json.load(open('.storage/evidence/r.json')); assert d['schema_version']=='run_record/1'"

# AC-2
hkit run-record --repo . --acceptance "true" --model openai/gpt-4o --tokens-in 2500 --tokens-out 5700 --out /tmp/r2.json && python3 -c "import json; d=json.load(open('/tmp/r2.json')); assert d['cost']['usd'] > 0"

# AC-3
# Baseline (failing): introduce fmt error, then:
# hkit run-record --repo . --acceptance "cargo fmt --all -- --check" --out .storage/evidence/baseline.json
# Fix: revert fmt error, then:
# hkit run-record --repo . --acceptance "cargo fmt --all -- --check" --compare .storage/evidence/baseline.json --out .storage/evidence/after.json
# Assert: python3 -c "import json; d=json.load(open('.storage/evidence/after.json')); assert d['verdict']=='IMPROVED'"

# BC-1
HKIT_CACHE=off hkit run-record --repo . --acceptance "true" --out /tmp/r3.json && echo "pass"
```

## 5. Gates

| Gate | Command | Where | Passes when |
|------|---------|-------|-------------|
| Schema validation | `python3 -c "import jsonschema; ..."` | CI | valid |
| Cost calc | `hkit run-record --model ...` | CI | usd > 0 |
| Counterfactual | integration test | CI | IMPROVED on fix |

## 5.1. Guardrails (ratchet on diff)

| Metric | Threshold | Configurable | Hint on violation |
|--------|-----------|-------------|-------------------|
| LCOM4 | == 1 | yes | "Split module into N cohesive parts" |
| Fan-out (Ce) | <= 7 | yes | "Extract dependency X to a port" |
| Instability (I) | I_origin >= I_destination | yes | "Invert dependency direction" |
| DIT | <= 1 | yes | "Replace inheritance with composition" |
| Demeter | <= 1 chain | yes | "Introduce intermediate method" |
| Cyclomatic complexity | configurable | yes | "Extract method for branch" |
| Taint (external input -> sink) | 0 violations | no | "Add sanitizer before sink" |
| Secret entropy | <= 4.5 bits | no | "Move secret to env/vault" |
| Unsafe/eval/CORS | 0 in diff | no | "Add // SAFETY: tag or remove" |
| Supply chain (new deps) | allowlist + audit | yes (allowlist) | "Add to allowlist or use existing" |

Hints are deterministic (metric name + value + threshold + suggested fix).
Security rules are not configurable.

## 5.0. Operational success metrics

Metrics are measured separately (not aggregated). Each is computed
independently. A milestone passes if at least one improves and none
regresses.

- Defect recurrence rate < 5% (baseline measured before milestone).
  Algorithm: defects recurring in window / total runs in window.
  Window: 7 days or 10 runs, whichever comes first (min 3 runs).
  Baseline protocol: measure before milestone, compare after.
  Proof: `hkit intel --diff --jit --repo .` counts recurring defects.
- Verified changes per dollar > baseline * 1.10 (10% increase).
  Algorithm: (verified changes / total dollars) > (baseline * 1.10).
  Window: 7 days.
  Baseline protocol: measure before milestone, compare after.
  Proof: `hkit run-record list --json` + `pricing.py` cost calculation.
- Cost per attempt < $0.10 for simple tasks.
  Simple task: <= 3 files changed, <= 100 diff lines, single acceptance command.
  Algorithm: cost_usd from pricing table. Window: per run.
  Proof: `hkit run-record show <id> --json` field `cost_usd`.
- Optional aggregated metric: verified quality per dollar =
  (verified changes - recurring defects) / total dollars. Window: 7 days.
- Metrics measured before and after each milestone.
- Pass condition: at least one metric improves AND none regresses.
  If a metric is UNCHANGED, it does not count as improve or regress.

### Metric config details

- Defect recurrence rate: denominator = total runs in window.
  Window = 7 days or 10 runs, whichever comes first (min 3 runs).
  Threshold configurable per project (default 5%).
- Verified changes per dollar: denominator = verified changes / total dollars.
  Window = 7 days. Threshold configurable per project (default +10%).
- Cost per attempt: denominator = cost_usd from pricing table.
  Window = per run. Threshold configurable per project (default $0.10).
- All thresholds stored in `.harness/config.yaml` under `metrics:` key.
- Security rules (taint, secrets, unsafe) are NOT configurable.
- Config schema: `schemas/harness_config.schema.json` validates metrics key.

## 5.2. Counterfactual baseline

- run_record captures pre-change state. After change, verify compares
  against baseline. If no improvement, milestone is blocked.
- Proof: before/after comparison in `hkit verify --diff --ratchet`.

## 5.1. Failure ownership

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

## 5.2. Architecture and test guardrails

### File size guardrails (AI-optimized)

- Sweet spot: 100-250 lines per file.
- Attention zone: 300-500 lines.
- Degradation zone: > 500 lines.
- Test files: up to 400-600 lines.
- Data/schema/mock files: isolated regardless of line count.
- Refactoring rule: max-lines = 300 (agent splits by responsibility).
- Cohesion over micro-files (1 file of 220 lines > 8 files of 30 lines).
- Existing ceiling: <= 750 lines (CONVENTIONS.md invariant 4).

### Readability guardrails (deterministic, no comments)

- Identifier entropy: block generic names in scopes > 5 lines.
- Max nesting depth: <= 3 levels per function.
- Effective SLOC per function: <= 30 lines.
- Variable live range: <= 15 lines.
- Arity: <= 3 parameters. No positional boolean flags.
- Magic literals: 0 unnamed outside named constants.
- Anti-slop comments: block inline + echo; allow only SAFETY/INVARIANT/
  WORKAROUND + public API docs.
- Native linters: Clippy (Rust), Biome (TS/JS), Credo (Elixir).
- Custom AST audit: tree-sitter multi-language evaluator (Rust binary).
- Ratchet mode on diff only.


- Vertical slices preferred over hexagonal for AI-generated code.
- H81 slices mapped to domain/port/adapter:
  Slice 1 (run_record): domain=RunRecord struct, port=AcceptanceRunner trait,
  adapter=CliRunner (executes acceptance command).
  Slice 2 (cost): domain=CostCalc, port=PriceProvider trait,
  adapter=LiteLlmPriceProvider (reads model_pricing.json).
  Slice 3 (counterfactual): domain=Verdict (IMPROVED/REGRESSED/UNCHANGED),
  port=BaselineStore trait, adapter=FileBaselineStore (reads/writes JSON).
  Each slice: <= 300 diff lines, fan-out <= 3, domain is pure (no I/O).
- Test layers (division of scope): unit (logic), integration (modules),
  contract (boundary), E2E/verify (full flow), performance (load),
  formal (proof, advanced), smoke, visual regression, mutation, property/fuzz,
  security, acceptance.
- Verify (E2E) generates artifacts: screenshots, logs, traces, coverage,
  input/output contract. Performance metrics belong to performance tests.
- Test guardrails: no skip/ignore without issue link, test logic not data,
  coverage of branches not lines (min 80% branch coverage), no vacuous tests.
  Operationalized in H81: (1) CI checks for @skip/@ignore without issue link;
  (2) branch coverage report in verify artifacts; (3) vacuous test linter
  rule (assert!(true) or empty body) blocks PR.
- Formal verification (advanced, not MVP): Rust Kani/Verus/Creusot;
  Python CrossHair/Hypothesis; TS type system + Z3; Elixir has no formal
  verification (Dialyzer + Credo + PropEr).
- Stack-agnostic: guardrails via AST (tree-sitter). Metrics are universal
  concepts, but applicability varies by stack (packs define which apply).
- Configurable thresholds per project; security rules are universal.

## 5.3. Enforcement (portability/docs/config boundaries)

- Config schema: `.harness/config.yaml` (repo-level) validated by JSON Schema in CI.
  Per-app override: `.harness/<app>/config.yaml` takes precedence over repo-level.
  Legacy fallback: `harness.yaml` at repo root (deprecated).
- Docs drift: CI fails if docs do not match generated output.
- Stack boundaries: each pack defines its guardrails. No cross-stack leakage.
- Pack-level enforcement: each pack (rust.json, python.json, typescript.json,
  elixir.json) defines its guardrails, thresholds, and native linter config.
  CI validates pack schema against `schemas/pack.schema.json`.
  Each pack must declare: language, linter, guardrails list, thresholds,
  metric applicability table.
- Enforcement mode: ratchet on diff (no regression, no legacy fix required).
- Validation cases: (1) config without metrics key uses defaults; (2) config
  with invalid threshold (negative) fails schema validation; (3) pack with
  missing guardrails list fails CI; (4) per-app override merges with
  repo-level (app wins on conflict).
- Proof: `hkit verify --diff --ratchet --layer all` runs all packs.

## 6. Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

Depends on: SPEC-H66 (acceptance criteria), SPEC-H63 (observability).

## 7. Size and risk

- Risk class: medium.
- 3 slices, largest ~200 diff lines.

Touch files:
- `crates/hkit-cli/src/run_record.rs` (new)
- `crates/hkit-cli/src/main.rs` (dispatch)
- `experiments/canonical_tasks/` (10 tasks)

## 8. Risks and rollback

| Risk | What limits it |
|------|----------------|
| Schema drift | JSON Schema validation in CI |
| Cost staleness | fetch_pricing.py updates from LiteLLM |

Rollback: revert the commit; schema remains backward-compatible.

## 8.1. Observability attribution

Each run_record links to:
- run_record_id (primary key).
- task_id, spec_id, milestone_id (traceability chain).
- Trace fields: tokens_in, tokens_out, cached_tokens, reasoning_tokens,
  cost_usd, latency_s, model, provider, verdict.
- Cost formula: cost_usd = (tokens_in * input_price + tokens_out * output_price
  + cached_tokens * cached_price + reasoning_tokens * reasoning_price) / 1e6.
  Prices from model_pricing.json (LiteLLM).
- Cost source: model_pricing.json (fetched from LiteLLM). Auto-calculated
  when tokens and model are provided.

## 8.2. Docs policy (for this spec)

- No comments in code (pointer or invariant only).
- Two doc types: authored and generated.
- Authored docs: vision, spec, ADR, tasks. Maintained by humans. Live in repo.
- Spec/task format: YAML (structured, machine-readable). Not Markdown.
  Horizon: future (V1+). MVP keeps current Markdown specs/tasks.
- Generated docs: reference, API, status. Produced by `hkit docs`. Views.
- Agents access all docs via CLI (`hkit docs`). Authored docs are also
  readable as files (they are source of truth). Generated docs are views.
- Code traceability: tags in code (`// @spec: SPEC-H81`, `// @task: T01`).
- Literature references: Ousterhout, Google eng-practices, DORA.
- Agents access generated docs via CLI. Authored docs are also readable as files.
- Generation workflow: `hkit docs` generates views from code and schema.
- Enforcement: CI checks that docs match generated output (drift = fail).
  Step 1: `hkit docs --check` exits 1 on drift.
  Step 2: `hkit docs --write` regenerates.
  Step 3: CI runs step 1 on every PR.
  Step 4: If drift, PR is blocked until step 2 is run and committed.
- Comment exception: only `// SAFETY:`, `// INVARIANT:`, or `// TODO:` with
  issue link. All other comments are blocked by lint.
- Proof: `hkit docs --check` exits 0 on clean tree.

## 9. Questions for the owner

| # | Question | Options | Recommendation |
|---|----------|---------|----------------|
| Q1 | Should run_record live in hkit CLI or in data-ml? | (a) hkit CLI (deterministic) ; (b) data-ml (Python) | (a) hkit CLI |
| Q2 | Should canonical tasks use hidden verifiers or visible tests? | (a) hidden (level 2-3) ; (b) visible (level 0-1) | (a) hidden |