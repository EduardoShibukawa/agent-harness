# Control Plane Vision (V4.7)

Status: draft (from chat analysis, 2026-12-27)

## 1. Center: the run record

The center of the new vision is the **run record** (`run_record/1` schema in `schemas/run_record.schema.json`), not replay and not KV cache. From it derive: context, evidence, counterfactual replay, and Gold.

A run record captures: repo, sha, workflow, attempt, agent, provider, model, cost (tokens, USD, latency), acceptance (command, exit code, output hash), verdict, artifacts, and parent record ID.

## 2. Replay is impossible; counterfactual re-execution is the answer

"100% replay" is impossible. Instead, re-execute against a baseline and measure pass rate relative to that baseline. The run record serves as a golden input (task + context), not a golden output.

- `parent_record_id` links before/after for traceability.
- Before fix: fail (score 0.0). After fix: pass (score 1.0). Result: IMPROVED.

## 3. Cache is an optimization, not a pillar

The run must pass with cache off. The engine enters as an HTTP adapter (the cavaco orchestrator already uses an OpenAI-compatible base URL), not via a harness_io crate.

## 4. Port by declared dependency closure, not magic graph

Merge only the tested tree. The port is by declared dependency closure, not a magic graph. No auto-merge; the workshop never pushes.

## 5. Docs are views, comments are pointers or invariants

- The allowlist of `.md` orders, not hides.
- Docs become generated views.
- Comments are either pointers or invariants. Prose is not a guardrail.

## 6. Guardrails climb a ladder

Type -> lint -> gate -> OS permission -> hook -> prose. Prose is not a guardrail. Guardrails live at the lowest possible level.

## 7. Medallion as data type, not folders

Bronze/silver/gold is a contract, not a directory. Queryable via DuckDB/parquet. Two uses:
- Score per rule (fire, false block, cost).
- Gold per unit of work as a context service.

## 8. Sharing: 1 schema, 2 stores, 1 key

- Schema: `schemas/run_record.json` (canonical).
- Stores: `.storage/evidence/` (local) + `evidence/` branch (JSONL monthly).
- Key: `record_id + repo/sha/workflow/attempt`.
- No Mongo now. Trigger: ~1M records or multi-writer.

## 9. Extensibility

- Rust: by data (schema/template/config) and external process (CLI + JSON). No in-process plugin/WASM/NIF.
- Lua embedded (mlua) closes the gap when data needs `if`.
- Stack: Rust at the gate, record, and AST. Elixir for glue/orchestration. Python for data/medallion/eval/judge. TS/Bun for specs and docs. Lua embedded for logic extension.

## 10. Judge LLM is a measured component, not a gate

- Rubric as data, gold set, agreement per dimension, false block, false pass.
- The judge is measured before it may gate anything.

## 11. First client: agent-harness itself

Then llm-homelab, then alti.

## 12. Autoresearch engine

The engine already exists (reps, min_gain, decide()). program.md only in fixtures meant the engine never ran against a real target. Now closed: real contract validates and runs. Port the llm-homelab method: paired_bench, A/A calibration, 8 gates, per-experiment verdict.

## 13. Three fields per task

1. Acceptance criterion (depends on type).
2. Cost (tokens/dollars).
3. Effect (defect gone from traces via re-execution vs baseline).

## 14. Acceptance by type

| Type | Criterion |
|------|-----------|
| Bug fix | failing test passes + E2E passes + no regression |
| Feature | hidden verifier passes + E2E passes + existing tests pass |
| Refactor | tests pass + measured complexity drops |
| Performance | latency/throughput within limit + E2E passes |
| Docs | zero broken anchors + symbol coverage |
| Security | secret scan clean + permission audit |
| Harness improvement | traces analyzed + recurring defect eliminated + system metric improves |

## 15. Cost is a system metric, not a task metric

"Changes verified per dollar" is the aggregate. Cost per provider: local $0, Gemini Flash ~$0.0025/attempt, gpt-4o-mini ~$0.0038, Claude Haiku ~$0.0078, gpt-4o ~$0.063, Claude Sonnet ~$0.093.

## 16. Telemetry: agentsview

agentsview is the best tool for session telemetry (80+ agents, SQLite, CLI+JSON, cache economics). Not in mise registry; installed as binary in ~/.local/bin/agentsview. Does not track direct LLM call costs (only agent sessions); run_record with cost_usd is the complement.