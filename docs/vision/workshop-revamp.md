# Workshop (Elixir) — Revamped Vision (Agent Runtime + Artisanal Harness)

## Purpose

`Workshop` is our agent runtime and our artisanal harness for this repo. It runs
the model loop, tools, trace, state, escalation, and the ADLC flow. It composes
its own harness using deterministic processes in the best-fit language.

All work here is done by LLM agents with dogfood. The owner builds this to improve
their own use and learn; every practice must prove itself through dogfood and
measurement.

It lives in `projects/orchestrator/` inside the same repo as `hkit` (two apps in
separate folders, one monorepo). Both tools know the repo has two apps.

## What Workshop is

- **A local OTP server, not a CLI.** The OTP server is the control plane; Mix tasks,
  the CLI and any UI are thin clients. Today it is an OTP app with Mix-task entry points
  and a Unix-socket channel host. Target: a supervised long-running server that starts
  with the **Unix domain socket** (owner-only, most efficient locally); other
  transports (local HTTP/JSON + event stream) come when a real client needs them.
  Message format starts as JSON; protobuf or another binary format is evaluated in
  SPEC for efficiency. Owner auth fail-closed, no public network by default. Use
  Elixir's strengths: supervision, concurrency, state, crash recovery, distribution.
- **Built as extensions over a separate minimal agent product.** The Elixir agent
  core is its own Mix app under `apps/cavaco/` (`:cavaco`, owner decision): small,
  extensible, open-closed. It owns the model loop, provider API, sessions, tool
  registry, extension points, local server/RPC, config hierarchy and tracing hooks.
  Workshop lives in `projects/orchestrator/`, depends on the cavaco app by path, and
  adapts it only through extension points; it never patches the agent core.
- Artisanal harness for this repo: state (SQLite event log), sandbox (OS-process
  code-mode), intent/design/JUDGE gate, AC verifier, risk/escalation, PR contract,
  setup, metrics. All of this lives in Workshop as extensions/config.
- Extension-first tooling: every tool is an extension. Built-in tools are default
  extensions. Extensions are mainly the agent's tooling, and also the place for other
  cases where Elixir is the bottleneck. Extensions can be Elixir, Rust (NIF), or shell
  (CLI).
- Loads `AGENTS.md`, skills, rules, and commands like any other agent, with
  progressive disclosure.
- Design inputs: [a0lite](https://github.com/agent0ai/a0lite) (tiny dispatching kernel,
  extensions that extend each other, config per scope, AGENTS.md hierarchy, prompts in
  `prompts/`) and [pi](https://github.com/earendil-works/pi) (minimal agent toolkit,
  extension tools/events, RPC mode, SDK). Copy ideas, not code.

## What Workshop is not

- Not coupled to `hkit`. It does not import `hkit`. It may call `hkit` (or any
  CLI) as an external tool, like any other.
- Not a generic cross-provider harness. That is `hkit`'s job. `Workshop` is ours.

## Integration with hkit (optional for Workshop, forbidden for Agent)

- **Dependency direction (owner decision):** the Agent has zero dependency on hkit or
  Workshop. Workshop (the owner's layer) may depend on hkit as an optional CLI/JSON
  tool through an extension. hkit depends on neither.
- If `hkit` is absent, Workshop skips the extension or falls back.
- Both share a data contract only: JSON schemas for data exchange plus the shared
  observability contract (W3C `traceparent`, local OTLP JSON spans, redacted records,
  versioned metric/schema names). Workshop passes `TRACEPARENT` to hkit CLI calls and
  joins hkit spans/receipts to the same trace; the UI shows hkit evidence. No shared
  code, no compile-time or runtime-start dependency, no shared process.
- Monorepo: Workshop works with a scoped workdir/app; hkit uses `.harness/<app>/config.yaml`.

## The factory the runtime owns

Workshop owns the pipeline (INTENT/SPEC/TASKS/JUDGE/VERIFIER + BASELINE gate) and runs
it without owner monitoring:
INTENT (WHAT) -> SPEC (HOW + trade-offs) -> TASKS (cheap models) -> JUDGE (quality,
conventions, cohesion, anti-slop) -> VERIFIER (real E2E proof by artifact type) with a
stored BASELINE so a regression fails the gate. The owner gives intent, answers
escalations and approves promotions.

- Cheap models execute TASKS; JUDGE and VERIFIER stay independent and fail closed.
- Baseline gate is ON from day 1 in this repo: the first real run seeds it and any
  regression fails the gate.
- JUDGE keeps JEV-as-Judge: cheap calibrated first pass, System-2 escalation.
- Local model runs first when the capability catalog says it can do the task; profiles
  are `budget` / `normal` / `fast` (SPEC-H59 metrics per model x profile x task).
- The verifier acts on the artifact: play a game, screenshot/video a web page, call the
  API (direct and through the frontend), run the CLI, run benchmarks. Not only unit tests.
- Baseline = scenario + real run + judged result + stored reference. Smarter than a
  plain eval because it compares behavior, not just assertions.

## Autonomy, owner entry points and review (owner vision, 2026-12-21)

- **Inputs (any trigger):** agent chat, Slack, GitHub issue, schedule/cron, monitoring
  or feedback alert.
- **Owner enters only for:** INTENT alignment/approval; async questions (a decision
  inbox; no session blocks); plan/spec review; promotions/overrides; defined triggers
  (risk, ambiguity, failed verify, cost).
- **Automatic after INTENT approval:** the agent pulls all approved INTENTs by itself,
  drafts SPEC+TASKS and runs the pipeline. Low-risk work proceeds within policy;
  anything needing an answer goes async; TASKS→JUDGE→VERIFIER→BASELINE run
  automatically; failures loop within a fixed budget; a regression fails the gate.
- **Plan/spec review (plannotator-style):** inline comments and marks on the plan,
  spec or screen/mockup; approve/deny with structured feedback; revision diff. Specs
  carry diagrams at two levels: macro flow (INTENT) and each concrete flow, plus
  architecture and WHY/trade-offs. The web UI stack stays the separate open INTENT;
  the review surface is a client of the server API.
- **Guardrails above prose:** recurring corrections become API changes or
  deterministic checks; old examples are cleaned up; runtime evidence (feature map,
  reusable CLI driver, screenshots/video) proves behavior; verification tokens count.

## Cheapest sufficient intelligence (decision ladder)

Use pure LLM last; every layer logs reason/confidence/route and fails closed:

0. **Deterministic** policy/checks/rules/types/lint/verifier/config — when clear and
   cheap, not rigid or dumb.
1. **Classifier (free or local-trained)** for repeated decisions: model tier
   (`frontier`/`middle`/`local`), should the owner enter the loop?, risk class,
   route/profile, task kind, stack/domain. Trained on our observability/outcome data;
   versioned, measured; low confidence falls through.
2. **JEV/Cleff calibrated judge** for cheap first-pass judgment (review triage, score,
   quality/risk) with escalation to System-2 when unsure; used a lot.
3. **Pure LLM** for open reasoning, design, code and hard judgment; wrapped by clear
   ACs, guardrails, verifiers and baseline comparison.

## Agent core vs Workshop (open-closed)

- **Agent core (product/app, minimal):** model loop, provider API, sessions, tool
  registry, extension/event bus (observe, rewrite or answer), local server/RPC,
  config scope hierarchy with trust, permission engine, tracing hooks, one default
  terminal tool. Nothing owner-specific. Open for extension, closed for edit.
- **Agent-first:** designed to be used by other agents. API/RPC/CLI with JSON,
  events and exit codes is the primary surface; TUI/web UI are clients. Bare or
  non-interactive mode, addressable sessions, streamed events, machine results.
- **Feature parity as extensions:** AGENTS.md/instructions, rules, skills,
  subagents, slash commands, hooks/mods, packages + marketplace, MCP, modes,
  memory, checkpoints, sandbox/browser, scheduling/background. Matrix:
  [agent feature matrix](agent-feature-matrix.md).
- **Workshop (owner-specific layer):** tools (read/search/edit, hkit bridge, verify,
  sandbox), process stages (INTENT/SPEC/TASKS/JUDGE/VERIFIER/BASELINE), state, events,
  escalation, metrics, context files. It plugs into the agent through extension points
  and config only; no core patch.
- Extension points: `Workshop.Extensions` events (`:tool_defs` today, `:tool_execute`
  planned; reconcile `:tools` vs `:tool_defs` in the refactor), `:agent_prompt`,
  `:agent_result`, server routes, `<workdir>/extensions/*.exs`,
  `~/.workshop/extensions/*.exs`, project files (AGENTS.md, skills, rules, commands,
  subagents) and config. Built-ins are default extensions.
- **Mods-like interface:** like Claude mods, an extension can be a set of event
  handlers that observe, rewrite or answer core events (`tool.call`,
  `prompt.submit`, `model.request`, `session.start`, `compact`, `ui.render`).
  Permission guards stay above mods; trust is explicit per scope.
- **Packages and marketplace:** one package format (manifest + skills + agents +
  hooks/mods + MCP + tools + config) installed from local path, git or registry,
  with conventions, validation, declared permissions, versioning and context cost.
  Start with a catalog/index; a hosted marketplace comes later if used.
- **Web UI:** a client of the server API, never the core. Separate open INTENT for
  stack, frameworks and WHY; research trade-offs first (Elixir and Rust are current
  candidates because both have strong frameworks).
- **Skills are directories:** `SKILL.md` + `scripts/` + `references/` + `assets/`.
  Only name, description and path enter the prompt. Scripts are declared (entry,
  runner, permissions) and run in the sandbox as child processes, never in the BEAM.
  Our own skills use TypeScript + bun (pinned by mise); other runners are allowed
  only when declared and allowed by policy.
- **Monorepo tooling:** mise pins tools and owns task/guardrail entry points; bun
  runs TypeScript scripts and tools, not bash. Hooks, verify and CI call the same
  mise tasks.
- The process stages are extensions too, pluggable at stage level with a fixed
  fail-closed contract, so the agent product can be used without Workshop.

## AI weakness rule

AI writes code well and is weak at maintenance, deletion, refactoring, cohesion,
extensibility and trade-offs. So the harness must carry those duties: JUDGE checks
cohesion/duplication/design, VERIFIER + baseline block drift, ratchets block growth,
subtraction-first is a rule, and delete/refactor work is an explicit task type. Inside
Workshop, prefer vertical slices; layer/hexagonal structure needs a measured reason.

## Extension model

- Tools register through `Workshop.Extensions` (`:tool_defs` exists today in
  `agent/tools.ex`; `:tool_execute` is planned for dynamic dispatch; built-ins have 8
  tool names: terminal, write_file, edit_file, read_file, search, task_get, verify,
  fast_check). Built-ins are defaults.
- Extensions live in `<workdir>/extensions/*.exs` and `~/.workshop/extensions/*.exs`.
- An extension can wrap or replace core behavior (`:agent_prompt`, `:agent_result`,
  `:tool_defs`/`:tool_execute`).
- Rust extensions are loaded as NIFs (Rustler) only when a measured bottleneck is
  CPU-bound, frequent and small (redaction, hashing, parsing, diff analysis). Long
  calls use dirty schedulers; no blocking I/O on normal schedulers; panics are caught;
  NIFs build per platform. Heavy or isolated work stays an external Rust binary over a
  Port. This is independent of `hkit`; `hkit` is never a NIF dependency.
- `hkit` reference extension: a template extension exposing `hkit_verify`,
  `hkit_intel`, and `hkit_contract` as tools. Ships as an example, not as default.

## Observability and evals (owner: most important)

- **Everything is observable.** Each stage, model call, tool call, judge, verifier and
  baseline emits events and spans with trace IDs. Redaction happens before any
  persistence. SQLite event log is the source of truth; local OTLP JSON export is
  optional. Errors are logged and shown to clients in the UI.
- **Metrics for our context:** tokens, cost, wall time, steps, tool calls/failures,
  retries/loops, compactions, judge verdict + reason + confidence + escalation,
  verifier result, baseline result/drop, escalation rate, owner overrides,
  skill/script/extension usage, and error classes. They let us evaluate real usage,
  find bugs and detect wrong judgments.
- **Evals are part of Workshop as an extension.** Workshop owns the eval runner
  (`Workshop.Eval.Runner`), fixed task datasets, hidden deterministic checks + judge
  cascade, fixed sample size before keep/drop, redacted records (`Recorder`), and
  anti-score-gaming guardrails. Failed real runs feed eval cases and baseline
  scenarios; one trace ID links event log, eval record and baseline.
- **External tools are optional consumers.** OTLP/JSONL export lets local/self-hosted
  tracing or eval UIs and prompt tools read our data when measured useful. No SaaS
  dependency and no network by default; deterministic checks are never replaced by an
  LLM judge.
- **hkit joins the same trace.** Workshop passes `TRACEPARENT` to hkit CLI calls; hkit
  spans and receipts link to the Workshop trace and appear in the same store/UI. The
  Agent itself emits events/spans but depends on neither hkit nor Workshop.
- Builds on [ADR-H10](../adr/ADR-H10-observability-traces-and-metrics.md) and
  [SPEC-H63](../apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md) (allowlisted spans,
  OTLP contract, metric dictionary). Responsibilities and flow of the three layers:
  [INTENT-V2 §4.3](../INTENT-V2.md).

## Deterministic processes

- Do deterministic work in the best-fit language: Rust for CPU-heavy work, Elixir
  for concurrency and state.
- Rust NIFs are added only with measured evidence of a bottleneck, never by
  anticipation.

## Context loading (like any agent)

- Load `AGENTS.md` from the workdir up to the root.
- Load `.workshop/skills/*/SKILL.md` (names and descriptions in the prompt,
  content on demand).
- Load `.workshop/rules/*.md`, `.workshop/commands/*.md` and docs that improve use.
- Precedence: global `~/.workshop/` -> project -> subdirectory.
- The same files can be composed by `hkit` (portable per-stack guidance); Workshop
  only loads and applies them at runtime.

## Self-improvement (testable here)

- Evidence -> proposal -> shadow run -> A/B -> judge -> promote with owner approval.
- Can run up to self-improvement inside `Workshop` using its own harness, without
  `hkit`.
- Future open INTENT (owner reference:
  [karpathy/autoresearch](https://github.com/karpathy/autoresearch)): the loop reads
  real agent usage (our Agent first; pi and opencode optional via adapters), extracts
  failures, proposes harness changes (skills, rules, AGENTS.md, prompts, subagents,
  config, process) and, for a local model, proposes model-improvement strategies such
  as a LoRA adapter trained on curated evidence. Fixed editable surface, fixed
  experiment budget, one clear metric, keep/discard, baseline comparison, owner
  promotion; no auto-edit of the core. Same idea as pi model adapters, adapted to our
  usage. Training data is not a blocker: LoRA adapters are measured on evals first.
- Related future inputs (INTENT-V2 §9, open-items 8–9): session-learned micro-skills,
  tool pruning and loop guard (TokenEconomizer) and reference-aware code retrieval
  (code graph from LSP/SCIP + MCP, spannercg); measure current session waste first.
  Doc-grounded knowledge packs are an hkit-side future input, usable by Workshop.

## Insights from real sessions (LLMH + agentsview, 30d)

- agent-harness churn 0.525 (vs llm-homelab 0.059): target with verify/ratchet + anti-slop.
- Compactions ~0.5/session both: target with context-budget + post-compaction capsule.
- Plan mode 0%: intentional; processes replace it.
- Subagents 0.175/session: orchestrator must be easy to use.
- Bash 60%: track/constrain tool patterns; context-budget advisory + tool hints.
- Cache hit 98.6% both: token economy works; reuse pattern in Workshop agent.

## Naming: the Barulho Universe

The project adopts a Brazilian bar-music metaphor for its components:
- **barulho** (noise) = the harness toolkit repo + Rust core/CLI — makes itself heard across any repo.
- **baixo** (bass) = the Elixir orchestrator/runtime — holds the harmony and tempo, like OTP supervision.
- **cavaco** (cavaquinho) = the minimal extensible Elixir agent — the rhythm guitar, small but essential.
- **clave** (clave) = the secrets vault — the key that unlocks the rhythm, encrypts credentials, injects at runtime.
- **afina** (tunes) = the adaptive harness — bootstrap (`init`/`attach`) and evolution (`dream`, self-improvement), like tuning an instrument before and during the show.
- `data-ml` stays `data-ml` (package rename optional, low priority).

This naming replaces "hkit", "workshop", "orchestrator" across code, config, docs, skills, and installed shims.
Each rename spec (R2–R5) updates ALL references with grep-based and REAL verification ACs.
R1 (cavaco) is tracked in SPEC-H73.

## Non-goals

- No coupling to `hkit` or to any single external tool.
- No auto-merge, no public network service (the server is local and owner-only), no
  bypass of hooks or verify.
