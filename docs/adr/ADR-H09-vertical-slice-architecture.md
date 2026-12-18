# ADR-H09: Vertical Slice Architecture for All Code, with a Performance-Only Exception

- **Status:** Accepted (owner decision, 2026-12-16)
- **Related:** [ADR-H07](ADR-H07-multi-project-and-adaptive-harness.md),
  [ADR-H08](ADR-H08-elixir-workshop-runtime.md),
  [CONVENTIONS.md](../../CONVENTIONS.md),
  [Stack best practices](../best-practices/README.md)

## Context

The stack best-practice pages already suggested vertical slices inside Rust, Python and
TypeScript. The owner wants this as a **repository-wide rule for all code** because it
improves composition, locality of change and maintainability, and keeps code readable
for humans (a codebase that humans cannot understand is slop even when an agent writes
100% of it).

Best practices are mandatory by default. A deviation is accepted only when it is tied
to a performance requirement that matters, with a written reason, and with the simpler
compliant option explained.

## Decision

1. **Vertical slices by default.** Organize code by use case/feature: entry/validation,
   core logic, state/output and tests sit together in one module or small feature
   folder. Do not create global layer folders (`controllers/`, `services/`, `models/`,
   `handlers/`) for new code. Keep public slice APIs small and hide detail inside (deep
   modules).
2. **Scope:** all code in this repository and future sibling projects:
   `crates/hkit-core`, `crates/hkit-cli`, `data-ml/src/hkit_data`, `adapters/`,
   `projects/orchestrator/` (Elixir) and `projects/adlc/`. Tests stay in the same slice
   as the behavior they protect, using the stack-standard location: ExUnit files under
   `test/` mirroring slice modules; Rust module tests or `tests/` files; Python tests
   beside the module.
3. **Existing boundaries win.** Vertical slices do not erase the architecture:
   `hkit-core` stays Sans-IO, `hkit-cli` stays a thin shell, `tree-sitter` stays CLI-only,
   the two-Rust-crate invariant holds, and ADLC -> orchestrator -> harness dependency is
   one way. Shared contracts/schemas and domain helpers stay shared; do not copy-paste
   them into slices (CONVENTIONS B8).
4. **No new crate/package per slice.** A slice is a module or feature folder, not a new
   Rust crate, Python package or Mix application unless a measured need requires it and
   an ADR approves it.
5. **Existing code is touched only when its slice changes.** No drive-by refactor of
   unrelated code. When a touched slice clearly violates the rule, fix it in the same
   PR if the diff stays small; otherwise open a spec/task.
6. **Deviation rule (best practices and vertical slices):**
   - A deviation must be stated in writing in the PR and/or next to the code (why the
     compliant option is worse, which performance requirement is at risk, expected or
     measured benefit).
   - Only performance requirements justify a deviation. Preference, taste, novelty,
     "faster to write" or "the agent prefers it" do not.
   - A structural or cross-slice deviation needs an ADR entry; a local one needs a short
     comment and a PR note. If the performance claim is not measured, mark it
     **unmeasured** and revisit; remove the deviation when it no longer pays
     (True Deletion, CONVENTIONS A6).
   - Safety guardrails (fail-closed, secrets, Bronze read-only, receipts) are never
     waived for performance.
7. **Enforcement for now:** design/review rubric (Gate 1), `hkit verify`, and each
   stack's formatter/linter/typecheck/test commands. No new mechanical gate in this ADR;
   add one only after a repeated failure proves it is needed.
8. **Code clarity:** names, types/contracts, small functions and tests carry the
   meaning. Comments explain why, invariants or sources, not what the code does
   (CONVENTIONS B13). "Fewer comments" never means "unreadable code".

## Consequences

- Changes stay local to a feature; reviews and context packages are smaller.
- Risk: duplicated helpers or too many tiny files. Guard against it with the Rule of
  Three, deep modules, the `<= 750` lines limit and shared-contract checks.
- New Elixir/ADLC code is born compliant; existing code migrates slice by slice.
- Any performance exception is auditable by its written reason and measurements.

## Non-goals

- Rewriting existing crates or modules only to reshape folders.
- Adding a third Rust crate or a new runtime package for a slice.
- Using performance as an excuse for unsafe or unverified code.

## Open questions

- Where to record local performance exceptions (PR note vs a small sidecar table in
  `docs/`)?
- Existing single-file host adapters stay as they are; a new deviation still needs a
  written performance reason (owner rule).
