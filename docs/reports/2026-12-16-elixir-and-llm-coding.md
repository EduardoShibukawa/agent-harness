---
type: Report
title: "Can Models Write Elixir? Evidence, Tooling and Limits"
date: 2026-12-16
status: reference
rag_index: false
tags: [elixir, llm, coding-agents, tooling, type-system, benchmark]
related:
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/best-practices/elixir.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/reports/2026-12-16-conversation-decisions-and-open-questions.md
---

# Can Models Write Elixir? Evidence, Tooling and Limits

Question: the owner believes models write Elixir well when Elixir tooling is available.
This report collects the evidence, the counterarguments and what we should measure
ourselves before relying on it for the workshop runtime.

Short answer: evidence is positive for pure/algorithmic Elixir and the feedback loop is
strong, but the headline benchmark is confounded and OTP/framework work is less proven.
Elixir is a defensible choice if we keep the API small, give agents good feedback
tooling and evaluate on our own tasks.

## 1. Evidence in favour

- **AutoCodeBench (Tencent, 2025, arXiv:2508.09101)**: 30+ models across 20 languages.
  Elixir had the highest completion rate; 97.5% of Elixir problems were solved by at
  least one model; Claude Opus 4 scored 80.3% on Elixir vs 74.9% C#, 72.5% Kotlin and
  40.3% Python (as cited by Dashbit and Luka Breitig).
- **Dashbit / José Valim (2026-02-05, "Why Elixir is the best language for AI")**:
  - immutability makes data flow explicit and supports local reasoning (less hidden
    state to reconstruct from context);
  - pattern matching and pipes constrain and linearize generation;
  - docs are first-class (`@doc`, HexDocs, verified `iex>` doctests), so examples in
    training data are more likely correct;
  - ecosystem stability (Elixir 1.x since 2014, Phoenix 1.x, Ecto v3 since 2018) reduces
    deprecated/conflicting API patterns;
  - feedback is fast: parallel compilation/tests, warnings with low false positives,
    `--warnings-as-errors` in CI;
  - runtime introspection (processes, state, pending work) is available to agents, e.g.
    Tidewave MCP.
- **Elixir 1.20 (released 2026-06-03)** is a gradually typed language: infers types for
  all language constructs from stdlib/dependency info, reports **verified bugs** and
  dead code without annotations, with few false positives. Requires Erlang/OTP 27+.
  Dialyzer still covers codebase-wide Success Typing that the compiler does not.
  Press coverage calls it a good fit for coding-agent loops because compile feedback is
  fast and deterministic; `mix compile --warnings-as-errors` becomes the cheapest check.
- **Tooling for agents:**
  - **ElixirLS MCP** (v0.29.0, Aug 2025; opt-in since v0.29.2): `find_definition`,
    `get_environment`, `get_docs`, `get_type_info`, `find_implementations`,
    `get_module_dependencies`.
  - **Tidewave Phoenix MCP**: `project_eval` on the running app, `execute_sql_query`,
    `get_docs` pinned to `mix.lock` versions, `get_logs`, `get_source_location`.
  - **HexDocs / `mix hex.search`** searches the exact dependency versions of the project.

## 2. Counter-evidence and limits

- **Benchmark critique (Luka Breitig, 2026-04-02):**
  - 14 of 20 languages (including Elixir) got problems translated from Python; only 6
    were native. The tasks test algorithmic pure functions, not GenServers, supervision
    or OTP.
  - the difficulty filter struggled on low-resource languages, removing fewer easy
    problems.
  - Elixir test cases were not manually verified (manual review covered only the six
    native languages).
  - the 97.5% upper bound suggests an easier problem set, not necessarily a language
    advantage (Python's upper bound was 63.3%).
  - training data: Elixir is roughly 0.05–0.2% of major datasets, 50–100x less than
    Python; models default to Python strongly.
  - "functional is not automatically easier": one study found compile error rates 43%
    for OCaml and 25% for Haskell vs 4.6% for Java (imperative bias).
  - framework-specific patterns and niche package combinations are where models still
    fail; Ash's author reported agents were "practically useless" without specialised
    context, then improved with targeted tooling.
  - few major benchmarks cover Elixir; outside AutoCodeBench, MultiPL-E is the main
    one. HumanEval, MBPP, SWE-bench and BigCodeBench do not test Elixir.
- **Gauntlet (oshlabs, July 2026)**: execution-graded Elixir benchmark with OTP tasks
  and a 500-item stdlib knowledge pack. In the first reported DeepSeek V4 Flash `core`
  run: generation pass@1 33.3%, pass@repair 57.6%, repair rate 50%, compile errors 5 of
  11 attempts. Shows cold OTP/framework generation is still weak and a test-repair loop
  helps. It also keeps generated code out of the harness BEAM and uses an OS-process
  timeout/process-group kill; it states process isolation is not a security boundary
  against adversarial code.
- **Doctests/hexdocs caveat:** verified docs improve the signal for public APIs and
  stdlib, but do not guarantee correct use of our private API, dependencies'
  interactions or OTP lifecycle.

## 3. What this means for our design

1. Give agents a **small, stable capability API** with short docs/examples and specs;
   do not expect them to infer a large private framework.
2. Make the feedback loop cheap and deterministic: `mix compile --warnings-as-errors`,
   Elixir 1.20 type feedback, `mix format --check-formatted`, ExUnit/doctests; Dialyzer
   optional (slow, noisy) rather than the first gate.
3. Expose **code intelligence and runtime introspection** where useful (ElixirLS MCP,
   Tidewave-style tools), but treat `project_eval` as privileged; code-mode agent code
   runs in a separate sandbox, never in the main BEAM (see SPEC-H62).
4. **Evaluate ourselves**: create a small Gauntlet-like Elixir task set (pure functions,
   GenServer/supervision, error handling, our capability API) and measure pass@1,
   pass@repair, tokens, and tool-call count per task. Use Gauntlet if it fits, but do
   not trust benchmark rankings alone.
5. Keep vertical slices (ADR-H09): smaller slices mean smaller context and clearer
   contracts for agents.

## 4. Open questions

- Which models/providers do we evaluate (frontier, middle, local) and on which Elixir
  tasks? Who owns the eval set and how often does it run?
- Which Elixir/OTP versions are supported (Elixir 1.20 + OTP 28? 1.21 when available)?
- How much agent context/tooling do we inject by default: ElixirLS MCP, Tidewave-style
  runtime tools, docs snippets? Which profile controls it?
- Is Dialyzer worth the CI cost after the 1.20 type checker, or optional per project?
- Does the code-mode sandbox use a separate BEAM node, an OS process with sandbox-exec,
  or a container? (Shared with SPEC-H62 open questions.)
- How do we measure "models write Elixir well" inside our own harness: token per solved
  task, retries, review findings, or pass@repair?

## Sources

- Dashbit: <https://dashbit.co/blog/why-elixir-best-language-for-ai>
- Luka Breitig: <https://lukabreitig.com/blog/llms-write-elixir>
- Elixir v1.20 release: <https://elixir-lang.org/blog/2026/06/03/elixir-v1-20-0-released>
- ElixirLS MCP: <https://github.com/elixir-lsp/elixir-ls>
- Tidewave Phoenix: <https://github.com/tidewave-ai/tidewave_phoenix>
- Gauntlet: <https://github.com/oshlabs/gauntlet>
- AutoCodeBench: <https://autocodebench.github.io/> (arXiv:2508.09101)
