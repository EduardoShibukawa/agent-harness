# Engineering Conventions — Minimalism, Anti-Test-Bloat & Anti-Slop

## Part A — The 10 Rules of Architectural Minimalism & Anti-Test-Bloat

1. **Simplicity First:** Write the smallest clear code that solves the exact scope. If 200 lines collapse to 50 without losing clarity, rewrite before delivering.
2. **Deep Modules (Ousterhout):** Prefer few cohesive modules with small public interfaces hiding rich logic. Pass-through wrappers, speculative layers (`service -> manager -> handler`), and `< 40 LOC` delegation-only files are forbidden.
3. **Rule of Three:** Zero traits, interfaces, generics, helpers, or new crates/modules for a single caller. Abstract only on the 3rd real stable occurrence or a genuine I/O or compilation boundary.
4. **Locality of Behavior:** Logic that changes together stays together so a single inspection reveals full behavior.
5. **Surgical Changes:** Every diff line traces to an explicit brief requirement. No drive-by refactors or defensive handling of impossible states.
6. **True Deletion (Anti Guard-and-Go):** When deprecating or replacing behavior, delete dead code, imports, and obsolete tests completely—never leave zombie `if`/fallback branches.
7. **Test Behavior, Not Implementation:** Test public interfaces and observable side effects so internal refactors keep tests green.
8. **Zero Internal Mocks:** Use real objects and in-process real execution (only fake or isolate true external boundaries like network or temp filesystems).
9. **Single-Branch Rule:** Add a test case only when production code genuinely branches on that distinction. Prefer 1 parameterized/property test over 10 repetitive examples.
10. **No Test Bloat:** Never write tests for getters/setters, trivial structs, compiler/type-checker guarantees, library defaults (`serde`/`pydantic`), or tautologies (`assert res is not None`).

## Part B — The 14 Anti-Slop Operational Conventions & Mechanical Gates

1. **Functional Core, Imperative Shell (Sans-IO):** Decision logic is pure and synchronous; I/O stays at CLI/boundary shells. *[gate: design review + property/determinism tests]*
2. **One Contract, One Source of Truth:** `schemas/*.schema.json` governs all Rust/Python/TS payloads with strict unknown-field rejection (`additionalProperties: false`). *[gate: `jsonschema` validation]*
3. **Zero Panics, `unsafe`, or Clandestine Silencing:** No unapproved `# noqa`, `# type: ignore`, `@ts-expect-error`, `.skip`, or `unwrap()`. *[gate: `ruff` / `clippy` / `biome`]*
4. **Zero Hardcoded Slugs or Local Paths in Routing:** Discover runtimes, quotas, and models dynamically; keep Bronze paths configurable with safe defaults. *[gate: config/discovery tests]*
5. **Absolute Fail-Closed Discipline:** Malformed JSON, unverified citations, missing evidence, or `0 tests executed` must exit non-zero (hooks `exit 2`, verify `exit 1`). *[gate: negative tests]*
6. **Zero Fake Faults & Zero Test Theater:** Every test guards a real costly failure mode (secret leak, non-idempotency, conservation break, hallucinated citation). *[gate: Gate 2 validator audit]*
7. **Small Surfaces & Anti-God-File:** Keep public APIs tight and cognitive complexity low without fragmenting into shallow files. *[gate: `ruff` + subtraction audit]*
8. **Zero Copy-Paste Duplication:** Reuse canonical helpers; do not duplicate redaction, hashing, or schema checks. *[gate: validator Gate 0/1]*
9. **Architectural Boundaries & Living Map:** Every module and directory must match `ARCHITECTURE.md`. *[gate: Gate 1 scope check]*
10. **Zero Doc-Sprawl & Prose Budget:** `AGENTS.md` stays `<= 80` lines (`CLAUDE.md` is the one-line `@AGENTS.md` import); no stray `.md` files outside `docs/`, `templates/`, `skills/*/SKILL.md`, and `projects/<name>/{AGENTS.md,README.md}` (each project's own entry map). *[gate: `wc -l AGENTS.md` + diff check]*
11. **Bronze Read-Only & Secret Hygiene:** External Bronze sources (`alti`, `opencode.db`, `~/.claude/`) are strictly read-only; secrets/PII are redacted before writing Silver, Gold, or `quarantine`. *[gate: canary test + `git status`]*
12. **Evidence-Based Self-Improvement:** Rules or refactors enter only from verified data and are evaluated via hierarchical `TaskReport` / `EpicReport` scorecards. *[gate: `EpicReport` receipts]*
13. **Comment & Prose Hygiene:** Comments explain why, not what; one line, two only when the second carries a new fact ("value is not length"); no banners, step narration, decorative emoji, vague TODOs or end markers; outcome claims in reports cite a receipt. *[gate: comment_slop ratchet + Gate 1 rubric]*
14. **Vertical Slices Everywhere & Performance-Only Exceptions:** All code (Rust, Python, TypeScript, Elixir and future projects) is organized by use case/feature; tests stay in the same slice using the stack-standard location (ExUnit `test/` mirroring slice modules, Rust module/`tests/` files, Python test beside the module); no layer folders or new crate/package per slice. Deviations from best practices or vertical slices need a written reason and are accepted only for a performance requirement that matters (state the compliant option and the expected/measured gain; mark unmeasured claims and remove stale exceptions). *[gate: Gate 1 design review + ADR-H09]*
