---
type: Reference
title: Elixir Best Practices
description: "Elixir guidance grounded in official Elixir 1.20 typing, ExUnit/doctests, ElixirLS/Tidewave tooling, Gauntlet findings and vertical slice architecture."
rag_index: false
tags: [best-practices, elixir, otp, types]
related:
  - docs/best-practices/README.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
updated: 2026-12-16T00:00:00Z
---

# Elixir Best Practices

Sources:
- [Elixir v1.20 release](https://elixir-lang.org/blog/2026/06/03/elixir-v1-20-0-released):
  gradual type inference, verified bugs and dead code.
- [Elixir documentation](https://hexdocs.pm/elixir) and
  [ExUnit](https://hexdocs.pm/ex_unit/): doctests, tests and `mix format`.
- [Dashbit — Why Elixir is the best language for AI](https://dashbit.co/blog/why-elixir-best-language-for-ai)
  and [Luka Breitig's critique](https://lukabreitig.com/blog/llms-write-elixir).
- [ElixirLS MCP](https://github.com/elixir-lsp/elixir-ls) and
  [Tidewave Phoenix](https://github.com/tidewave-ai/tidewave_phoenix): code intelligence
  and runtime introspection for agents.
- [Gauntlet](https://github.com/oshlabs/gauntlet): execution-graded Elixir benchmark;
  sandbox and OTP/framework weaknesses.
- [Vertical Slice Architecture (Jimmy Bogard)](https://www.jimmybogard.com/vertical-slice-architecture/).

## Rules

1. **Vertical slices.** Group each use case/feature (entry, validation, state/logic,
   effects and tests) in one module or feature folder. Do not create layer folders or a
   new Mix app per slice without measured need; follow ADR-H09.
2. **Functional core, effects at the edge.** Pure data transformations and state
   transitions first; keep IO, time, randomness and process messaging at explicit
   boundaries. Supervision recovers processes; it does not make effects deterministic.
3. **Explicit contracts.** Use pattern matching, `with` for error tuples and guards to
   make invalid inputs visible. Add `@spec`/typespecs to public functions and `@doc` with
   examples (doctests when practical). Elixir 1.20 type inference plus
   `mix compile --warnings-as-errors` is the cheapest gate; Dialyzer is optional extra
   coverage for whole-codebase success typing.
4. **Processes are not durable memory.** Store acknowledged work in a durable store
   (event log/SQLite or Ecto) before replying; design restart recovery and idempotent
   commands. A supervisor restores the process, not its lost GenServer state.
5. **Fail closed, no silent defaults.** Return tagged tuples/explicit errors at
   boundaries; avoid `rescue`/`catch` hiding failures. Bound every wait, call timeout and
   retry (`Task.async_stream`, `GenServer.call` timeouts, supervisors).
6. **Never `Code.eval_string` untrusted model text in the main BEAM.** Run agent code in
   a separate OS process/container with limits, restricted filesystem, no network by
   default and no secrets. Avoid dynamic atom creation from untrusted input.
7. **Small modules and files.** Keep files `<= 750` lines formatted; split by feature.
   Public API small, implementation hidden. Comments explain why/invariants, not what.
8. **Format, compile, test.** `mix format --check-formatted`,
   `mix compile --warnings-as-errors` and `mix test` are gates. Co-locate tests; use
   ExUnit tags for slow/external tests, fake time/HTTP rather than real network.
9. **Rust boundary.** Call the Rust harness via CLI/JSON (Port) with a bounded timeout
   and receipt. Use NIF only for a small pure function after review; never for guardrails,
   verification or blocking work.
10. **Performance exceptions are explicit.** A deviation from a simpler compliant design
    needs a measured or stated performance requirement and a written reason (ADR-H09);
    otherwise simplify.
11. **Agent tooling.** Prefer compiler errors/warnings plus code intelligence
    (ElixirLS MCP, docs pinned to `mix.lock`, runtime introspection) over long prose.
    Treat `project_eval` as privileged. Evaluate Elixir agent quality on our own tasks.

<!-- # SPEC-H75:AC-5 -->
## Checkable guardrails (mise/bun)

Idiomatic-OTP rules that are deterministic and reviewable:

- **Supervision over rescue:** every long-lived process sits under a supervision tree
  with a restart strategy; no `rescue`/`catch` hiding failures (rules 2, 5).
- **Pure decisions at the core:** state transitions and policy decisions are pure
  functions; IO, time, randomness and messaging stay at explicit edges (rule 2).
- **Never `Code.eval_string`/`Code.eval_quoted`/`Code.compile_string` on model input**
  in the main BEAM; agent code runs in a separate OS process with limits, no network
  by default and no secrets (rule 6). Dynamic atom creation from untrusted input is
  forbidden (`String.to_existing_atom` only).
- **Bounded waits:** every `GenServer.call`, `Task.async_stream` and retry has an
  explicit timeout (rule 5).
- **Gates:** `mix format --check-formatted`, `mix compile --warnings-as-errors` and
  `mix test` pass per app (`mise run workshop:check`, `mise run cavaco:check`).

Repo-level guardrails (`bun scripts/guardrails.ts`, `mise run guardrails`) enforce
the mise/bun surface for all stacks: files `<= 750` lines, no new bash scripts,
docs budget, required mise tasks.
