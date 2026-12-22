# INTENT — V2 (agent-harness / Workshop)

Date: 2026-12-21. Status: PLANNING ONLY (owner answers recorded; SPEC and refactor pending).

## 1. Goal

Build a software factory that runs **without the owner monitoring it**: intent goes in,
verified change comes out. The owner defines WHAT and approves promotions. Deterministic
processes and cheap agents execute, judge and verify the work.

**Principle (owner decision): all work here is done by LLM agents with dogfood.** The
owner builds this to improve their own use and to learn, guided by what they judge to
be good practices. Every practice must prove itself through dogfood and measurement,
not authority; the repo is the lab.

## 2. The work pipeline (owner's model)

| Stage | Question | Output | Who runs it | Existing anchor |
| --- | --- | --- | --- | --- |
| **INTENT** | WHAT? | Aligned idea: goal, target, non-goals, invariants, success signal | Owner + strong model | This doc, `Workshop.IntentContract` |
| **SPEC** | HOW? | Design with best stack, trade-offs, boundaries (vertical slices, open-closed), ACs and recipes | Strong model + design gate | `docs/specs/*`, `DesignPacket`, `AcContract`, ADR-H12 |
| **TASKS** | Execute | Small slices (`touch`, `tests_frozen`, `done_when`) | Cheap/free models (save expensive tokens) | `templates/worker_brief.md`, hkit contract layer, sandbox |
| **JUDGE** | Is it good? | Correct, no bugs, follows conventions, best practices, design patterns, cohesion; flags refactor/slop | Independent model (different family when possible) | Judge cascade, anti-slop ratchet, `CONVENTIONS.md` |
| **VERIFIER** | Does it REALLY work? | End-to-end proof by artifact type: game -> play it; web -> screenshots (video for animations); API -> flow via frontend + direct edge-case calls + contract checks; CLI -> run it; engine -> benchmarks | Deterministic recipes + model only to score artifacts | `verify_*`, `visual_judge`, `harness/eval`, `harness/ab_test`, SPEC-H66 recipes |
| **BASELINE** | No regression | Stored behavior/score baseline per artifact; a drop fails the gate | Deterministic | Slop ratchet, feature baseline, SPEC-H39; behavior baseline still missing |

Rules (owner decisions):

- **Baseline gate is ON from day 1 in this repo.** We start from zero and use only here,
  so there is no legacy mode to protect. The first real run records the baseline; any
  later drop fails the gate.
- **JUDGE keeps JEV-as-Judge from the main vision:** cheap calibrated first pass, then
  escalate to System-2 (strong model) when unsure. It is never only cheap self-review.
- Cheap models may execute TASKS. JUDGE and VERIFIER fail closed.
- VERIFIER is executable proof; JUDGE is qualitative review.
- The baseline is what makes it **smarter than a plain eval**: scenario + real run + judge
  of the result + stored baseline compared on every change.

## 2.1 Observability and evals (owner: most important)

- **Everything is observable.** Every stage, model call, tool call, judge, verifier
  and baseline run emits events and spans with trace IDs. Redaction happens before
  persistence. The SQLite event log is the source of truth; local OTLP JSON export is
  optional. Errors are logged and shown to clients.
- **Metrics for our context:** tokens, cost, wall time, steps, tool calls and
  failures, retries/loops, compactions, judge verdict + reason + confidence +
  escalation, verifier result, baseline result/drop, escalation rate, owner
  overrides, skill/script/extension usage, and error classes. Without them we cannot
  evaluate usage, find bugs, or detect wrong judgments and wrong behavior.
- **Evals make sense and belong to Workshop as an extension.** Workshop owns the
  eval runner, fixed task datasets, deterministic/hidden checks + judge cascade, fixed
  sample size before keep/drop, redacted records and anti-score-gaming guardrails.
  External tools (OTLP-compatible tracing/eval UIs, prompt tools) are optional
  consumers fed by OTLP/JSONL export; no SaaS dependency and no network by default.
- **Observability feeds evals and baselines:** real failed runs become eval cases and
  baseline scenarios; evals validate prompt/skill/model/profile changes before
  promotion. Every stage reports one trace ID that links event log, eval record and
  baseline. Builds on [ADR-H10](adr/ADR-H10-observability-traces-and-metrics.md) and
  [SPEC-H63](apps/hkit/specs/SPEC-H63-observability-traces-and-metrics.md) (allowlisted spans,
  OTLP contract, metric dictionary).
- **Applies to hkit too, with a shared contract (owner decision):** hkit commands
  (verify, intel, judge, contracts) and Workshop both emit the same observability
  contract: W3C trace context (`traceparent`), local OTLP JSON spans, redaction before
  persistence, and versioned JSON schemas for records/metrics. Workshop passes
  `TRACEPARENT` to hkit CLI calls, so hkit spans and receipts join the Workshop trace;
  Workshop reads hkit JSON and shows hkit evidence. No shared code or import: the
  contract is data only.

## 2.2 Autonomy and owner entry points (owner vision, 2026-12-21)

Owner reference: Lauren Tan, *All Code Is Slop (Except Mine)* — "do not automate a
bad loop", inverse trust pyramid, code is memory, verification as the largest token
share ([report](reports/2026-12-16-lauren-tan-reference.md)).

- **Inputs (any trigger):** agent chat, Slack, GitHub issue, schedule/cron, monitoring
  or feedback alert.
- **Owner enters only for:** (1) the initial request and INTENT alignment (discuss like
  this conversation until both agree) + INTENT approval; (2) answers to async
  questions — SPEC/TASKS that need a decision go to an async decision inbox and no
  session blocks; (3) plan/spec review — annotate the plan, spec or screen/mockup,
  point where to change or what is wrong, approve/deny with structured feedback and a
  revision diff; (4) promotions/overrides and defined triggers (risk, ambiguity,
  failed verify, cost).
- **Automatic after INTENT approval:** the agent pulls all approved INTENTs by itself,
  drafts SPEC+TASKS, and runs the pipeline. Low-risk work proceeds within policy;
  anything needing an answer goes async; JUDGE→VERIFIER→BASELINE run automatically;
  failures loop within a fixed budget; a regression fails the gate.
- **Specs carry diagrams:** one diagram for the macro flow (INTENT) and one for each
  concrete flow, plus architecture and WHY/trade-offs. Plan review is a first-class
  surface (plannotator-style: inline annotations, marks, structured feedback back to
  the agent, revision diff). The exact web UI stack remains the separate open INTENT.
- **Guardrails above prose:** recurring corrections become API changes or deterministic
  checks; old examples are cleaned up (code is memory); runtime evidence (feature map,
  reusable CLI driver, screenshots/video) proves behavior; verification tokens are
  tracked.

## 2.3 Decision ladder (cheapest sufficient intelligence)

LLM is expensive and very good; use pure LLM last. Every layer logs reason,
confidence and route; errors or low confidence fail closed and fall through:

0. **Deterministic** policy/checks/rules/types/lint/verifier/config — when a rule is
   clear and cheap, not rigid or dumb; never false blocks.
1. **Classifier (free or local-trained)** for repeated decisions with observable
   labels: model tier (`frontier`/`middle`/`local`), should the owner enter the loop?,
   risk class, route/profile, task kind, stack/domain. Train on our own observability
   and outcome data; small, versioned, measured; low confidence falls through.
2. **JEV/Cleff calibrated judge** for cheap first-pass judgment (review triage, score,
   quality/risk) with confidence and escalation to System-2 when unsure; use it a lot
   because classification is much cheaper with it.
3. **Pure LLM** for open reasoning, design, writing code and hard judgment;
   non-deterministic and highest cost; wrapped by clear ACs, guardrails, verifiers and
   baseline comparison.

## 3. Factory outcome

- The owner acts as an async API: give intent, answer escalations, approve promotions.
- No monitoring: the orchestrator drives slices and escalates only on defined triggers
  (risk, ambiguity, failed verify, cost).
- Autonomy is earned by measured outcomes (policy L1-L4); never automate a bad loop.

## 4. Two apps, one monorepo

- **One repo, no new repo** (owner decision). Two apps live in separate folders:
  `hkit` stays at the current root paths (ADR-H07) and Workshop lives in
  `projects/orchestrator/`. This is a monolith by design.
- **Both tools understand the monorepo:** hkit uses per-app config
  (`.harness/<app>/config.yaml`, per-app verify rules); Workshop uses a scoped workdir
  and its own `AGENTS.md`, skills and rules. Neither imports the other.
- **Monorepo tooling: mise + bun (owner decision).** mise pins tools and is the one
  entry point for tasks and guardrails (`mise run check`, `test`, `fmt`, `lint`);
  scripts and small tools are TypeScript run with bun, not bash. Guardrails (hooks,
  verify, CI) call mise tasks, so the same gate runs locally and in CI.
- Both are harnesses in the owner's view, and they complement each other: hkit composes
  the portable harness (skills, AGENTS.md, rules, docs, per-stack guidance, checks);
  Workshop runs the agent and the process on top of it.
- **Dependency direction (owner decision):** the Agent has no dependency on hkit or
  Workshop. Workshop (the owner's layer) may depend on hkit as an optional CLI/JSON
  tool, with fallback when hkit is absent. hkit depends on neither: it stays portable
  and works alone. Shared observability is data only (trace context + OTLP/JSON
  schemas), never imports or shared processes. Details in §4.3.
- **The Elixir agent is its own minimal product (owner decision).** The agent core is
  small, extensible and open-closed: model loop, provider API, sessions, tool registry,
  extension points, local server/RPC, config hierarchy, tracing hooks. It knows nothing
  about the owner's workflow. Workshop is the owner's workflow built as **extensions on
  top of the agent** (tools, INTENT/SPEC/TASKS/JUDGE/VERIFIER/BASELINE, sandbox, state,
  escalation, metrics). Workshop adapts the agent through extension points and never
  patches its core. **Physical split (owner decision): separate Mix apps** — the agent
  in `apps/cavaco/`, Workshop in `projects/orchestrator/`, depending on it by path.
- **Agent-first (owner decision):** the agent is designed to be used by other agents.
  API/RPC/CLI with JSON, events and exit codes is the primary surface; human TUI and
  web UI are clients among others. Needs a non-interactive/bare mode, addressable
  sessions, streamed events and machine-readable results.
- **Feature parity as extensions (owner decision):** support everything major agents
  support, as extensions: AGENTS.md/instructions, rules, skills, subagents, slash
  commands, hooks/mods, plugins/packages + marketplace, MCP, permissions/modes, memory,
  sessions, checkpoints, sandbox/browser, scheduling/background. Matrix:
  [agent feature matrix](vision/agent-feature-matrix.md).

| Concern | hkit | Workshop |
| --- | --- | --- |
| Deterministic floor: hooks/guards, verify, receipts, redaction, context budget, quota, route | Owns | Calls via CLI/JSON when present |
| Portable craft library and composition: per-stack architecture/patterns/best practices, templates and generators for AGENTS.md, rules, skills, docs, skills calibration | Owns | Loads and applies those files at runtime |
| Repo-specific craft and decisions | Lives in the repo; composed with hkit | Reads and enforces them during runs |
| Agent loop, tools/extensions, subagents, observability | Never | Agent core owns loop, tool registry and extension API; Workshop adds tools/subagents as extensions |
| Sandbox, state, escalation, workflow process | Never | Workshop extensions |
| Process stages INTENT/SPEC/TASKS/JUDGE/VERIFIER/BASELINE | Deterministic contracts, recipes, baseline policy and comparison, judge cascade | Orchestrates the stages and dispatches roles |
| Model capability catalog and profiles (budget/normal/fast) | Owns the catalog, profiles and routing data | Selects the model per role from it |
| Runtime shape | CLI + on-demand process; no daemon | Long-running local OTP server; CLI/HTTP clients are thin |
| Elixir agent core (separate minimal product) | Never | Agent core owns loop, sessions, tools, extension API, server/RPC; Workshop is a set of extensions over it |

### 4.1 hkit — the portable harness

- **Belongs here:** deterministic floor, verify, receipts, redaction, context budget,
  route/quota, medallion, judge/verify CLIs that need no agent loop; **plus portable
  craft**: per-stack architecture, design patterns and best practices, and the
  composition of AGENTS.md, rules, skills, docs and guidance that help the agent use
  the repo well. It should understand what the user wants (setup) and guide the agent;
  deterministic where possible, guidance where not.
- **Does not belong:** agent loop, tool dispatch, the process orchestrator, one repo's
  local craft hardcoded in the core.
- **Is it really artisanal?** Test: remove hkit from a repo. If nothing is lost, the
  feature does not belong in hkit. Craft stays in the repo; only the proven floor,
  reusable primitives and portable guidance stay in hkit.
- **How to validate hkit:** (1) cold-start: fresh repo -> build harness from zero ->
  one real task -> measure tokens per change and defect escape; (2) removal test: ablate
  each feature, delete it when no measured value; (3) usage loop: more use produces more
  evidence (Bronze -> Gold), evidence produces proposals, proposals are A/B measured and
  promoted only with owner approval. This is how "the more we use it, the better it gets"
  is tested rather than assumed (SPEC-H59/H60, `dream --once`).

### 4.2 Workshop — the real runtime harness (agent + harness + process)

- Workshop is the owner's layer over the minimal agent core: process (the pipeline
  above), workflow tools, sandbox, state, escalation and observability, all as
  extensions/config. hkit is an optional CLI/JSON tool, never a dependency.
- **Server-first (owner decision):** Workshop is a long-running local OTP server, not a
  CLI. Today it is an OTP application (supervision tree, GenServer orchestrator, SQLite
  event log) with Mix tasks as entry points and one Unix-socket host
  (`mix workshop.channel serve`). Target: the OTP server is the control plane. **Start
  with the Unix domain socket** (owner-only, most efficient locally); other transports
  (local HTTP/JSON + event stream) are added when a real client needs them. Message
  format starts as JSON; protobuf or another binary format is evaluated in SPEC for
  efficiency (schema, tooling, debuggability). Mix tasks and any UI are thin clients.
  Use Elixir's strengths: supervision, concurrency, state, distribution, and crash
  recovery. Owner auth stays fail-closed; no public network by default.
- **Rust inside Elixir (Rustler) with evidence:** Rust NIFs only for a measured
  bottleneck that is CPU-bound, frequent and small (for example redaction, tree hashing,
  parsing, diff analysis). Long calls use dirty schedulers; no blocking I/O on normal
  schedulers; panics are caught; NIFs are built per platform. A NIF ships with a
  pure-Elixir fallback path: a caught error is logged, shown to clients, and the
  fallback runs. Default for heavy or isolated work stays an external Rust binary over
  a Port (`hkit` is one). `hkit` is never a NIF dependency: reuse of Rust code would be
  a separate, decoupled crate.
- **Open-closed:** the core is stable and owned by the owner via spec. Adaptation happens
  only through extension points: `Workshop.Extensions` events (`:tool_defs` today,
  `:tool_execute` planned; reconcile whether `:tools` renames `:tool_defs` in the
  refactor), `<workdir>/extensions/*.exs` and `~/.workshop/extensions/*.exs`, project
  files (AGENTS.md, skills, rules, commands, subagents) and config. Nobody edits the
  core to customize it. Extensions are mainly the agent's tooling; they are also the
  place for other cases where Elixir is the bottleneck (an Elixir, Rust NIF or
  external CLI extension).
- **Vertical slices over layers:** inside Workshop too. Layer/hexagonal structure only
  with a measured reason (ADR-H09).
- **AI weakness rule:** AI writes code well; it is weak at maintenance, deletion,
  refactoring, cohesion, extensibility and trade-offs. So JUDGE owns cohesion/duplication,
  VERIFIER + baseline blocks drift, ratchets block growth, subtraction-first stays a rule,
  and delete/refactor work is an explicit task type.
- **References:** [pi](https://github.com/earendil-works/pi) (minimal extensible agent:
  unified LLM API, agent loop, extensions, RPC mode, SDK, durable runtime) and
  [a0lite](https://github.com/agent0ai/a0lite) (tiny kernel that only dispatches,
  everything else is an extension that can wrap other extensions, one terminal tool,
  settings per scope, AGENTS.md hierarchy, prompts in `prompts/`) are design inputs for
  the agent core. Take the small-kernel/open-closed/extensible-everything ideas and the
  RPC/server client idea; do not copy their code or runtime.

### 4.3 How hkit, Agent and Workshop work together (responsibilities)

One-way dependencies: **Agent <- Workshop (may call hkit optionally) ; hkit alone**.
hkit never calls Workshop or Agent; Agent never calls hkit or Workshop.

| Layer | What it is | What it adds | Depends on | Does not do |
| --- | --- | --- | --- | --- |
| **Agent** (`apps/cavaco/`, Cavaco) | Minimal extensible runtime product | Model loop, providers, sessions, tool registry, extension/mods bus, local server/RPC, config scope + trust, permissions/modes, tracing hooks; parity features as extensions (skills, subagents, MCP, hooks/mods, packages, memory, sandbox tools, scheduling) | Nothing (no hkit, no Workshop) | Owner workflow, pipeline, repo craft, deterministic verify/floor |
| **Workshop** (`projects/orchestrator/`) | Owner layer over Agent: factory process + local OTP server | Process stages INTENT/SPEC/TASKS/JUDGE/VERIFIER + BASELINE, workflow tools (hkit bridge, verify, sandbox), state (SQLite event log), escalation, evals, metrics/traces store, clients/UI | Agent (path); hkit optional CLI/JSON (skip/fallback if absent) | Agent core internals, portable harness core, repo-agnostic floor |
| **hkit** (repo root paths) | Portable harness/toolkit for any repo and any agent | Deterministic floor (hooks, verify, receipts, redaction, context budget, quota, route), portable craft (per-stack architecture/patterns/best practices, AGENTS.md/rules/skills composition), judge/verify/baseline CLIs and policies, model capability catalog + profiles | Nothing | Agent loop, tool dispatch, process orchestration, owner workflow |

**End-to-end flow (one task):**

1. A client (other agent, CLI, UI) sends the intent/task to the Workshop server over
   the Unix socket (JSON first) with a trace ID.
2. Workshop loads repo craft composed by hkit (AGENTS.md, skills, rules, stack
   guidance), picks the model from the hkit catalog per profile, and starts a task on
   the Agent core or a cheap/local model in a worktree.
3. TASKS execute; model calls and tool calls emit spans/events.
4. JUDGE runs the cheap calibrated first pass + System-2 escalation; hkit judge/
   anti-slop evidence is used when hkit is present.
5. VERIFIER + BASELINE run the real recipe; Workshop calls `hkit verify` with
   `TRACEPARENT` for rules/ratchet/receipts; the first run stores the baseline; a
   later drop fails the gate.
6. hkit spans and receipts join the same Workshop trace; the Workshop event log is
   the owner's source of truth for the UI, evals and baselines. hkit can run alone in
   any repo and emits its own local OTLP JSON.

**Degradation and contracts:** without hkit, Workshop still runs (skips hkit tools,
uses its own checks; gates stay fail-closed). Without Workshop, Agent works as a
product and hkit works in any repo. Shared contracts are data only: CLI/JSON, versioned
JSON schemas, W3C `traceparent`, local OTLP JSON, redaction before persistence. No
shared code, imports or processes.

## 5. Models: capability catalog and profiles

- Every model we add gets a **capability record**: what it is good at, role fit, and
  measured results (success, tokens per task, cost, latency, context limits, verify
  pass rate). No model is assumed good at a stage without this record.
- **Two axes:** capability tier (`frontier`, `middle`, `local`; ARQ-H03/SPEC-H59)
  and routing profile (`budget` = free or lowest spend, `normal` = balanced, `fast` =
  low latency). The existing `profile_metrics.py` calls the capability tier "profile",
  so the SPEC/refactor must rename or map the two without breaking that module.
  Metrics are recorded per model x profile x task type; a default is promoted only
  after measured A/B.
- **Local first:** if a capable local model exists, execution uses it, because it has
  no marginal API cost. Stronger or paid models are used when capability or confidence
  is not enough, and for JUDGE escalation. Local still has hidden cost (latency,
  context, quality), so it is measured like any other model.
- **Save tokens always:** context budget, JIT context and minimal prompts; token cost is
  a gate, not a hope.
- JEV-as-Judge fits here: cheap first pass for triage/risk, System-2 escalation when
  unsure (SPEC-H01, SPEC-H65, `judge_cascade.py`).

## 6. Agent capabilities as extensions (feature parity)

- Parity with Claude Code, Antigravity, pi, opencode, a0lite and Codex is a goal;
  every capability beyond the minimal core is an extension. Full matrix and sources:
  [agent feature matrix](vision/agent-feature-matrix.md).
- **Mods-like interface (owner likes Claude mods):** event handlers can observe,
  rewrite or answer core events (`tool.call`, `prompt.submit`, `model.request`,
  `session.start`, `compact`, `ui.render`). Guards (permissions, hooks) stay above
  mods; trust is explicit per scope.
- **Packages and marketplace:** one package format (manifest + skills + agents +
  hooks/mods + MCP + tools + config) installed from local path, git or registry,
  with conventions, validation, declared permissions, versioning and context cost.
  Start with a catalog/index; a hosted marketplace comes later if used.
- **Subagents:** Markdown + YAML frontmatter (`name`, `description` + body = system
  prompt), Claude Code and Antigravity styles, loaded by scope, invoked by the
  coordinator in isolated context. Details:
  [subagents reference](vision/subagents-reference.md).
- **Skills can carry scripts, not only Markdown.** A skill is a directory: `SKILL.md`
  plus `scripts/`, `references/`, `assets/`. The prompt shows only name, description
  and path; the model reads `SKILL.md` and runs declared scripts in the sandbox.
  Our skills write scripts in TypeScript and run them with bun; mise pins the
  runtime. Third-party skills may ship other languages, so each script runs through
  the declared runner (bun for TS/JS, mise-managed tool otherwise) with a declared
  permission set, never inside the BEAM.
- **Web UI (separate open INTENT):** a client of the server API. It is not decided
  here. A future INTENT will research the stack, frameworks and WHY: Elixir and Rust are
  current candidates because both have strong frameworks, and the trade-offs and
  research come first.

## 7. Sequencing (owner decision)

1. **Validate current state.** The audit is done:
   [flow audit](reports/2026-12-21-flow-audit.md). Measure the current baseline before
   changes (tests, `hkit verify`, tokens, churn).
2. **Refactor plan and refactor first (owner decision), by vertical slices, with
   design patterns and best practices per stack:** Rust follows the Google Rust
   practices (and project conventions); Elixir follows idiomatic OTP/Elixir patterns;
   each app uses what fits its stack. The audit fixes structure and boundaries and
   makes the two-app monorepo explicit before implementing this INTENT.
3. **Baseline first is hkit itself (owner decision):** decouple hkit from this repo,
   install it locally (for example `~/.local/bin/hkit` via `hkit install-user`), and
   dogfood it on real repos to prove it works from any repo. The first baseline is hkit's
   own dogfood baseline; then add baseline types by owner priority (software engineer,
   platform engineer, AI engineer).
4. **Then SPEC for this INTENT, JUDGE passes (local qwen4), implement in vertical slices.**
5. Per-stack architecture, design patterns and best practices are part of hkit; they
   guide the agent and become deterministic checks where possible.
6. **Implementation specs (draft, not implemented):** [SPEC-H73](apps/agent/specs/SPEC-H73-minimal-agent-product.md)
   (Agent product/extensions), [SPEC-H74](apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md)
   (Workshop server/pipeline/observability/evals), [SPEC-H75](apps/hkit/specs/SPEC-H75-hkit-dogfood-and-observability.md)
   (hkit dogfood/install/observability/craft), [SPEC-H76](apps/workshop/specs/SPEC-H76-autonomous-intake-plan-review-and-diagrams.md)
   (autonomous intake/inbox/plan review/diagram specs), [SPEC-H77](apps/workshop/specs/SPEC-H77-decision-ladder-and-local-classifiers.md)
   (decision ladder and local classifiers). Tasks under `docs/tasks/SPEC-H73..H77/` are
   sized for local qwen4 or pi + NVIDIA workers; JUDGE runs on everything after
   implementation.
7. **Vision and milestones updated (2026-12-21):** [VISION_AND_MVP.md](../VISION_AND_MVP.md)
   now carries the V2 slice map (S0 planning → S1 hkit dogfood → S2 Agent → S3 Workshop
   → S4 autonomy/review → S5 decision ladder → S6 future INTENTs), the autonomy/owner
   entry model and the decision ladder. Slices S4/S5 have draft SPEC-H76/SPEC-H77;
   nothing is implemented until the owner approves.

## 8. What "first vertical slice" means (explanation)

A vertical slice is one thin path through **all** stages, not one layer done well.
First proof (owner decision): use what we already have as dogfood. The SPEC and TASKS
for this pipeline are the first real input; the run itself is the first baseline. Each
next task/spec reuses the same pipeline and keeps validating that it works.

Steps of that slice:

1. INTENT: a short goal, target, non-goals and success signal.
2. SPEC: design, trade-offs, ACs and verification recipes.
3. TASKS: a cheap/local model applies the small change in a worktree.
4. JUDGE: local qwen4 scores quality, conventions and cohesion; unsure -> escalate.
5. VERIFIER: real proof runs: tests and `hkit verify` on the diff.
6. BASELINE: first run stores the baseline; a second run with a planted regression
   must fail the gate.

The slice is done when this loop runs end to end and the owner can see the evidence
and the baseline gate fail on regression.

## 8.1 Answers recorded and remaining confirmations

Answered by owner (2026-12-21):

1. Refactor = vertical slices + stack-specific design patterns + stack best practices
   (Google Rust practices for Rust; idiomatic OTP for Elixir).
2. Workshop becomes a local OTP server; CLI/HTTP are thin clients. Rustler NIFs are an
   option for measured Elixir bottlenecks; extensions are mainly agent tooling.
3. First baseline = hkit dogfood: decouple, local install, works on any repo.
4. References: [a0lite](https://github.com/agent0ai/a0lite) and
   [pi](https://github.com/earendil-works/pi). Take the minimal open-closed agent
   kernel and extension model; Agent is a separate product, Workshop is its extension.
5. Parity: support everything the major agents do as extensions (skills, rules,
   subagents, MCP, hooks/mods, packages, modes, memory, sessions, sandbox, server);
   marketplace later. Agent is agent-first (used by other agents); web UI is a client
   and its stack is a separate open INTENT (research first; Elixir and Rust are
   candidates). Matrix: [agent feature matrix](vision/agent-feature-matrix.md).

First proof slice (resolved): dogfood. Write the SPEC and TASKS for the pipeline
itself, run them through the pipeline on this repo, store the first baseline, and let
each next SPEC/TASK validate the pipeline again.

Resolved (owner decisions, 2026-12-21; details in
[open items](vision/open-items.md)):

1. Baseline type order after hkit dogfood: CLI/lib -> API service -> data/AI eval ->
   web UI, each added when a real task needs it.
2. Server API shape: Unix socket first (most efficient locally); other transports
   later when needed. Start with JSON; compare protobuf/binary format in SPEC.
3. Rustler gate: accepted — Port default, NIF only with a profiled bottleneck.
4. Agent split: separate Mix apps (`apps/cavaco/` and `projects/orchestrator/`).

Still open as a separate INTENT:

5. Web UI: stack, frameworks and WHY. Research first; Elixir and Rust are current
   candidates because both have strong frameworks.

Owner priority added (2026-12-21):

6. **Observability is the most important requirement.** Everything we do and evaluate
   must be observable with metrics that matter for our context (usage, errors, bugs,
   wrong judgments). Evals belong to Workshop as an extension (runner, datasets,
   records, guardrails); external tools are optional consumers via OTLP/JSONL export.
   Details in §2.1.
7. **Autonomy with defined owner entry points (owner vision, 2026-12-21).** Owner
   enters for INTENT alignment/approval, async questions, plan/spec review,
   promotions/overrides and defined triggers; everything after INTENT approval is
   automatic. Inputs: agent chat, Slack, GitHub issue, schedule/cron, alert. Specs
   include diagrams for the macro INTENT + each flow + architecture + WHY/trade-offs;
   plan review supports inline annotations (plannotator-style). Details in §2.2.
8. **Decision ladder (owner direction, 2026-12-21).** Deterministic (when sensible, not
   rigid) → classifier (free or local-trained) → JEV/Cleff calibrated judge → pure
   LLM last; use classifiers/judges a lot for repeated classification. Details in
   §2.3.
9. **Reference stance (owner, 2026-12-21):** LLM is expensive but very good and very
   fast; clear ACs, guardrails and verifiers make it reliable; the process adds the
   deterministic part (Lauren Tan talk).
10. **Draft specs for the new slices (2026-12-21, planning only):** SPEC-H76 covers
    autonomous intake, async decision inbox, plan review and diagram specs; SPEC-H77
    covers the decision ladder and local classifiers. No implementation until owner
    approval.

## 9. Separate activities (not INTENT)

- Flow/state audit, docs coverage and scores: `docs/reports/2026-12-21-flow-audit.md`.
- Context-bloat / MCP: decided in specs, with a written WHY for each tool.
- **Future INTENT — self-improvement (autoresearch-style, owner reference):** inspired by
  [karpathy/autoresearch](https://github.com/karpathy/autoresearch) (small editable
  surface, fixed experiment budget, one clear metric, propose -> run -> measure ->
  keep/discard, human edits the program/instructions, never the loop core).
  Workshop: a future INTENT where the loop reads real agent usage (our Agent first;
  other agents such as pi and opencode optional), finds failures, proposes harness
  changes (skills, rules, AGENTS.md, prompts, subagents, config, process) and, for a
  local model, proposes model-improvement strategies such as a LoRA adapter trained on
  curated evidence; every change is measured against the baseline and promoted only by
  the owner. **Training data is not a blocker** (owner decision): adapters such as LoRA
  are the mitigation for weaker local-model coverage and are measured on the eval set
  before any use. pi already has model adapters; adapt the same idea to our usage. hkit:
  same evidence -> proposal -> A/B -> owner promotion loop (SPEC-H59/H60, `dream
  --once`) with autoresearch's fixed budget and keep/discard discipline. Details stay
  in that future INTENT, not here.
- **Future INTENT — code graph and retrieval (owner reference, evidence-first):**
  [spannercg](https://github.com/cloudspannerecosystem/spannercg) (shared code graph
  built from SCIP compiler-exact indexes and served over MCP) and
  [TokenEconomizer](https://github.com/microsoft/TokenEconomizer) (learns per-repo
  micro-skills, tool pruning and failure-loop intervention from finished sessions).
  The Go tool the owner remembers resolving all references from its AST/type info over
  MCP/LSP is likely `gopls`/`guru` (confirm name). Owner direction: replace dumb `read`
  calls with reference-aware retrieval for any language (LSP/SCIP where available;
  tree-sitter fallback otherwise) and learn repo facts from sessions. Evaluate first:
  measure how much context and tool budget current sessions spend finding and
  re-reading code; extend `hkit` code-intel and add learned facts/tool pruning/loop
  guard only with measured savings. Details stay in that future INTENT.
- **Future INTENT — doc-grounded conventions and knowledge tool (owner idea, possible
  product):** given a stack or tool, return credible best practices, conventions,
  trade-offs and the WHY, grounded in real documentation that is fetched and indexed
  with provenance and version; ask and adapt to owner preferences and the session
  stack. Start inside hkit as versioned knowledge packs (official docs, standards,
  credible sources, citations); evaluate with baseline whether decisions improve and
  tokens drop. Generalizable beyond IT to a general doc-grounded advisor (possible
  commercial product later); risks to study: doc staleness/versioning, licensing/ToS,
  index cost, trust/provenance, evaluation. Not part of V2 specs; details stay in that
  future INTENT.
- SPEC handoff notes (from the judge review): `Workshop.Extensions.load/1` uses
  `Code.eval_file/1` in the main BEAM and must be aligned with
  `projects/orchestrator/AGENTS.md` (no `Code.eval_*` of model input; per-scope trust);
  define where a Rustler NIF crate lives relative to the AGENTS.md invariant "Strictly 2
  Rust crates"; add `.harness/apps/cavaco/config.yaml` plus a mise task for
  `apps/cavaco/` (root `.harness/config.yaml` lists stacks `[rust, python]`; Elixir
  uses verify rules + per-app config).

## 10. Non-goals / invariants

- Bronze read-only. Zero secret/PII leak. `.storage/` out of git. Fail-closed verify.
- No implementation until INTENT is confirmed, SPEC is written and JUDGE passes.
- No push without owner approval.
- `hkit verify --diff --ratchet --layer all` must stay PASS.
