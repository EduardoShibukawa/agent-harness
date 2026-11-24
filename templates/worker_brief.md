# Worker Brief Template (`hkit`)

## 0. Trace Seed (dogfood gap #2 — faça isto primeiro)
```bash
export TRACEPARENT="00-<trace-id-32hex>-<span-id-16hex>-01"
export TRACESTATE="orca.worktree=<worktree>,orca.run_id=<run_id>,parent=<task>"
~/.local/bin/hkit run worker-env --spec "<spec>" --agent opencode --worktree <worktree> --model <model>
```
Cole os blocos `export` impressos pelo comando acima no spec do worker.

## 1. Verifiable Objective (What, Not How)
- **Task ID:** `<T-id>`
- **Deliverable & Acceptance Criteria:** `<exact schema/behavior/command checks>`

## 2. Ownership & Immutable Non-Goals
- **Owns (disjoint):** `<exact paths allowed to change>`
- **Non-Goals (FORBIDDEN):** `<explicit list of deferred features, crates, and read-only repos>`

## 3. Minimalism Budget
- **New files:** `<= <N>`
- **Estimated net diff:** `<= <X> LOC`

## 4. Design Gate (<= 10 lines BEFORE editing code)
1. **Edit / Delete:** `<what changes and what gets deleted>`
2. **Simplest Deep Module:** `<how to avoid single-caller wrappers/traits/files>`
3. **Open Ambiguities:** `<none or exact question>`

## 5. High-Risk Invariants to Prove
- `<negative test / conservation / security canary / mutation sanity check>`

## 6. Mandatory Subtraction Self-Audit (on completion)
- *"What was I able to delete, merge, or simplify before finishing?"*
- Exact verification command output + commit SHA (never `--no-verify`).
- **NO AMEND:** use incremental fixup commits; amended SHAs invalidate the coordinator's merge gate.
