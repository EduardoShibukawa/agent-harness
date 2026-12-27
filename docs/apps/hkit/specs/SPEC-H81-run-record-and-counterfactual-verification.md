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
horizon: V2
status: draft
delivery: draft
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

- [ ] **AC-1** `hkit run-record --repo . --acceptance "cargo fmt --all -- --check"` writes a valid `run_record/1` JSON to `.storage/evidence/`.
- [ ] **AC-2** Cost is auto-calculated when `--model` and `--tokens-in`/`--tokens-out` are provided.
- [ ] **AC-3** `hkit run-record --compare <baseline_record>` re-executes acceptance and reports IMPROVED/REGRESSED/UNCHANGED.
- [ ] **AC-4** `parent_record_id` links before/after records.
- [ ] **AC-5** 10 canonical tasks exist in `experiments/canonical_tasks/` with hidden verifiers.
- [ ] **AC-6** Each canonical task has a run_record with verdict, cost, and parent link.
- [ ] **BC-1** Run with cache off still passes (cache is optimization, not pillar).

## 4. Verifier

```sh
# AC-1
hkit run-record --repo . --acceptance "true" --out /tmp/r.json && python3 -c "import json; d=json.load(open('/tmp/r.json')); assert d['schema_version']=='run_record/1'"

# AC-2
hkit run-record --repo . --acceptance "true" --model openai/gpt-4o --tokens-in 2500 --tokens-out 5700 --out /tmp/r2.json && python3 -c "import json; d=json.load(open('/tmp/r2.json')); assert d['cost']['usd'] > 0"

# AC-3
# (requires baseline record; tested in integration)

# BC-1
HKIT_CACHE=off hkit run-record --repo . --acceptance "true" --out /tmp/r3.json && echo "pass"
```

## 5. Gates

| Gate | Command | Where | Passes when |
|------|---------|-------|-------------|
| Schema validation | `python3 -c "import jsonschema; ..."` | CI | valid |
| Cost calc | `hkit run-record --model ...` | CI | usd > 0 |
| Counterfactual | integration test | CI | IMPROVED on fix |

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

## 9. Questions for the owner

| # | Question | Options | Recommendation |
|---|----------|---------|----------------|
| Q1 | Should run_record live in hkit CLI or in data-ml? | (a) hkit CLI (deterministic) ; (b) data-ml (Python) | (a) hkit CLI |
| Q2 | Should canonical tasks use hidden verifiers or visible tests? | (a) hidden (level 2-3) ; (b) visible (level 0-1) | (a) hidden |