---
type: Reference
title: Stack Best Practices
description: "Short, source-based engineering guidance for each stack used in the repo. Guidance for planning and setup; deterministic checks stay in packs and verify."
rag_index: false
tags: [best-practices, rust, python, typescript, elixir, references]
related:
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/architecture/ARQ-H03-adaptive-harness-intent.md
  - CONVENTIONS.md
updated: 2026-12-16T00:00:00Z
---

# Stack Best Practices

Short guidance for agents and setup (SPEC-H59), one page per stack used today:

- [Rust](rust.md) — vertical slices inside the crate, Comprehensive Rust, API guidelines.
- [Python](python.md) — typed boundaries, Ruff, pytest, PEP 8 and PEP 20.
- [TypeScript](typescript.md) — strict types, ESLint/Prettier, Vitest, feature slices.
- [Elixir](elixir.md) — functional core/effects, typespecs, Elixir 1.20 typing, doctests, supervision, sandboxed code mode.

## How these pages are used

- **Not gates.** Deterministic checks (`fmt`, lint, types, tests, `hkit verify`) remain
  the gates. These pages guide planning, generated project skills and hints.
- **Project rules win.** A repo may add stricter rules. When guidance conflicts with
  `AGENTS.md` or the spec, follow the repo and flag the conflict.
- **Vertical slices everywhere (ADR-H09).** Organize all code by feature/use case
  with tests beside behavior, in every stack and future sibling project. Do not create
  layer folders or add a new Rust crate, Python package or Mix app just to make a
  slice. A deviation is accepted only for a performance requirement that matters, with
  a written reason (what the compliant option costs and the expected/measured gain);
  unmeasured claims stay marked and stale exceptions are deleted.
- **Sources are cited.** Always link the origin of a rule. Do not invent rules without a
  source or a local failure that proved them.

## Common rules

1. Make the smallest change that meets the spec; follow existing patterns first.
2. Parse and validate at boundaries; keep pure logic separate from I/O.
3. Fail closed: explicit errors, no silent fallback, no swallowed exceptions.
4. No dead code, no speculative abstraction, no duplicate implementation.
5. Tests sit near behavior and are deterministic; no real network or clock without a
   fixture. Add a regression test for a fixed bug where the project has tests.
6. Files stay within the repo limit: `<= 750` lines formatted; comments explain why.
7. Verify with the project's declared commands; report what was actually run.
8. Verification layers beyond classic tests: see
   [formal verification and AI testing](../reports/2026-12-16-formal-verification-and-ai-testing.md).
