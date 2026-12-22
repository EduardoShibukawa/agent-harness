---
type: Reference
title: Rust Best Practices
description: "Rust guidance grounded in Comprehensive Rust, the Rust API Guidelines and vertical slice architecture, adapted to the two-crate invariant."
rag_index: false
tags: [best-practices, rust]
related:
  - docs/best-practices/README.md
  - AGENTS.md
updated: 2026-12-16T00:00:00Z
---

# Rust Best Practices

Sources:
- [Comprehensive Rust (Google)](https://google.github.io/comprehensive-rust/): ownership,
  error handling, generics, traits, smart pointers and concurrency course.
- [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/): naming, traits,
  interoperability and documentation.
- [Rust Style Guide](https://doc.rust-lang.org/style-guide/) and
  [Clippy](https://doc.rust-lang.org/clippy/): formatting and lint rules.
- [Vertical Slice Architecture (Jimmy Bogard)](https://www.jimmybogard.com/vertical-slice-architecture/):
  group code by use case, not by technical layer.

## Rules

1. **Vertical slices, not new crates.** Inside `hkit-core` or `hkit-cli`, group a use
   case (input, validation, logic, state/output) in one module or small module folder.
   Keep the two-crate invariant (`hkit-core` Sans-IO, `hkit-cli` thin shell); a feature
   slice never adds a crate.
2. **Parse at the boundary.** Deserialize and validate external input once; pass typed
   values inward. Make invalid states unrepresentable with enums and newtypes. Use
   exhaustive `match`.
3. **Small public surface.** Keep items private unless another module needs them. Return
   typed errors and propagate with `?`. No `unwrap`/`expect` in library paths unless the
   invariant is enforced right before it.
4. **Ownership first.** Borrow before cloning. Pass slices and iterators. No premature
   `Arc`/`Mutex` or global mutable state; the core stays Sans-IO and deterministic.
5. **No `unsafe` without need.** If required, isolate it and document the safety
   invariant next to it.
6. **Tests beside behavior.** Unit tests in the same module; integration tests in
   `crates/*/tests/`. Tests are deterministic: no real clock, network or host path unless
   provided by a fixture.
7. **Format and lint are gates.** `cargo fmt --all -- --check` and
   `cargo clippy --workspace --all-targets -- -D warnings` must pass. Keep files
   `<= 750` lines formatted.
8. **Comments say why.** Do not restate the code; explain an invariant, tradeoff or
   source.

<!-- # SPEC-H75:AC-5 -->
## Checkable guardrails (mise/bun)

Deterministic rules enforced by `bun scripts/guardrails.ts` (`mise run guardrails`),
fail-closed with exit 1:

- source files `<= 750` lines formatted (test files excluded);
- no new `.sh` scripts — new tooling is TypeScript on bun, one mise task surface;
- required mise tasks exist (`test`, `test-all`, `lint`, `guardrails`, …);
- `AGENTS.md` `<= 80` lines; no new root-level `.md` files (convention rule 10);
- `packs/rust.json` keeps its required fields plus `best_practices` and `craft_rules`.

The machine-readable craft rules live in `packs/rust.json` (`craft_rules`): no
`unwrap`/`expect` in library paths, parse at the boundary, borrow before clone, no
`unsafe` without a documented invariant, tests beside behavior, fmt/clippy as gates.
Google Rust practices (Comprehensive Rust) are the source for error handling,
ownership and module-size guidance above; project conventions (two-crate invariant,
`<= 750` lines) take precedence on conflicts.
