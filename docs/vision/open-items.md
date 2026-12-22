# Open items — owner alignment record

Date: 2026-12-21. Decisions from the owner, with the options we compared. Items 1–4 and
6 are decided; item 5 is deferred to a separate open INTENT. Item 7 is an open language
decision; items 8–9 are owner ideas for future INTENTs; item 10 is the owner direction
for autonomy, plan review and the decision ladder (not yet in SPEC-H73..H75); item 11
is the owner direction for memory and Open Knowledge (OKF) (SPEC-H78, draft).

## 1. Baseline type order after hkit dogfood

Status: decided — CLI/lib -> API service -> data/AI eval -> web UI, each added when a
real task needs it.

A baseline stores a real reference run per artifact type (scenario + run + judged
result). A later run that drops below it fails the gate. CLI/lib is the cheapest and
most deterministic proof and proves the baseline engine itself. API needs request
flows and edge cases. Data/AI eval needs golden datasets and scores; repeatable but
slower and noisy. Web UI is the hardest (browser, screenshots/video, visual judge), so
it comes last.

## 2. Server API shape

Status: decided — Unix socket first (most efficient locally); other transports
(local HTTP/JSON + event stream) later when a real client needs them. Format starts as
JSON; protobuf or another binary format is compared in SPEC (schema, tooling,
debuggability, actual gain on localhost).

The server stays owner-only and fail-closed. Endpoints when the protocol is defined:
submit, status, inbox (cursor + wait), answer, stream.

## 3. Rustler gate

Status: decided — Port/external Rust binary by default; NIF only with a profiled
bottleneck and a written reason. `hkit` is never a NIF dependency.

Owner note: a NIF ships with a pure-Elixir fallback; errors are caught, logged, shown
to clients and the fallback runs. Rustler catches Rust panics before they unwind into
C, so a panic becomes an Elixir exception. Residual risk is only a native fault (unsafe
code, segfault/abort, OOM, stack overflow) or a hung call (a normal NIF cannot be
killed and blocks a scheduler). Rules: safe Rust only, small pure functions, no
blocking I/O, dirty schedulers for long calls, fuzz/property tests, timeouts.

## 4. Agent split (physical layout)

Status: decided — separate Mix apps: Cavaco (agent core) in `apps/cavaco/`, Workshop in
`projects/orchestrator/` depending on it by path. App name is `:cavaco` and module
prefix is `Cavaco.*` (renamed from `:cavaco`/`Agent.*` by SPEC-R1). Mise tasks
run both check/tests.

## 5. Web UI stack

Status: moved to a separate open INTENT. The web UI is a client of the server API,
never the core. Research stack, frameworks, trade-offs and WHY first. Current
candidates: Elixir (Phoenix LiveView on the same OTP server) and Rust (framework
research), plus a TypeScript SPA with bun as a client option. No choice now.

## 6. Evals: in Workshop or external tool?

Status: decided direction (owner priority, INTENT-V2 §2.1 and §8.1 item 6) — evals make
sense and belong to Workshop as an extension.

Workshop owns the eval runner, fixed task datasets, deterministic/hidden checks +
judge cascade, fixed sample size before keep/drop, redacted records and anti-score-
gaming guardrails (`Workshop.Eval.Runner` and `Recorder` already exist). Failed real
runs feed eval cases and baseline scenarios; one trace ID links event log, eval record
and baseline. External tools are optional consumers via OTLP/JSONL export, not a
dependency, no network by default.

## 7. Agent implementation language: Elixir or another stack?

Status: owner asked for trade-offs (2026-12-21); recommendation is to keep Elixir,
revisit only with measured pain. SPEC-H73 is written for Elixir.

Elixir advantages: I/O-bound agent loop fits BEAM; supervision and per-session
processes give isolation, concurrency for tools/subagents and crash recovery; OTP
fits the long-running local socket server and event streaming; one language shared
with Workshop (path dependency, tests, tracing) while Agent stays independent; mix,
JSON built-in, matching, immutable decisions and open-closed extension model fit.

Elixir risks: smaller LLM training corpus than Python/TS/Rust (weak/local models may
err more; JUDGE/VERIFIER/ratchet compensate); dynamic typing (typespecs are not
enforced, Dialyzer not in MVP); shipping a standalone product to other people needs
an Erlang release/escript (heavier than a single Rust/Bun binary); LLM/MCP SDK
ecosystem is smaller than TS/Python (OpenAI-compatible HTTP + JSON is simple; MCP
client is hand-rolled); hot loops need Rust via Port/NIF.

Alternatives: Rust gives a single binary, speed and strong Google-style rules, but
slower iteration, harder concurrency and no natural in-process mods/extensions (would
need WASM/Lua/external processes). TypeScript + bun gives the biggest agent/LLM
ecosystem and a single-file runtime the owner already uses, but a second server stack
next to Workshop, weaker fault isolation than OTP and NPM supply-chain care.

Recommendation: Elixir core + Rust for CPU-heavy work (Port default, NIF with
evidence) + TypeScript/bun for skill scripts; keep the Unix socket/JSON protocol
language-agnostic so the implementation can be replaced later if measured needs
(distribution, startup/RAM, missing libs, model quality) justify it.

Owner note (2026-12-21): training data is **not** a blocker. A LoRA adapter for the
local model is the mitigation; it is trained on curated evidence and measured against
the baseline before use (INTENT-V2 §9).

## 8. Code graph, retrieval and session-learned savings (future input)

Status: owner idea recorded for a future INTENT; not in SPEC-H73..H75.

References: [spannercg](https://github.com/cloudspannerecosystem/spannercg) (shared
code graph from SCIP compiler-exact indexes, served over MCP: source, call paths,
blast radius in one call) and
[TokenEconomizer](https://github.com/microsoft/TokenEconomizer) (learns per-repo
micro-skills, tool pruning and failure-loop intervention from finished sessions). The
Go tool the owner forgot likely uses `gopls`/`guru` (AST/type info) to resolve all
references and expose it over MCP.

Idea: stop calling `read` blindly; give the agent reference-aware retrieval for any
language, and learn repo facts from real sessions. Plan: measure first how much
context/tool budget current sessions spend searching, re-reading and rediscovering
facts; then extend `hkit` code-intel (LSP/SCIP where available, tree-sitter fallback)
and add session-learned facts, tool pruning and loop guard only with measured savings.

## 9. Stack/domain knowledge tool from real docs + preferences (product idea)

Status: owner idea recorded for a future INTENT; not in SPEC-H73..H75.

From a stack or tool, return credible best practices, conventions, trade-offs and the
WHY, grounded in real documentation fetched and indexed with provenance and version,
adapting by asking about preferences and reading the session stack. Start inside hkit
as versioned knowledge packs (official docs, standards, credible sources, citations)
and evaluate with baseline whether decisions improve and tokens drop. Generalizable
beyond IT to a general doc-grounded advisor (possible product). Risks: stale docs and
versioning, licensing/ToS, index cost, trust/provenance, evaluation.

## 10. Autonomy, plan review and decision ladder (owner direction)

Status: owner direction (2026-12-21); recorded in INTENT-V2 §2.2–§2.3 and
`VISION_AND_MVP.md`. Slices V2-S4 (autonomous intake, async decision inbox, plan
review surface, diagram specs) and V2-S5 (decision ladder/classifiers) have draft
SPEC-H76 and SPEC-H77; implementation waits for owner approval.

- **Autonomy:** owner enters only for INTENT alignment/approval, async questions,
  plan/spec review, promotions/overrides and defined triggers (risk, ambiguity, failed
  verify, cost). After INTENT approval the agent pulls all approved INTENTs by itself
  and runs SPEC/TASKS/JUDGE/VERIFIER/BASELINE. Inputs: agent chat, Slack, GitHub issue,
  schedule/cron, monitoring or feedback alert.
- **Plan/spec review:** plannotator-style inline annotations and marks on plans,
  specs, screens/mockups; approve/deny with structured feedback and revision diff.
  Specs include diagrams for the macro flow (INTENT) and each concrete flow, plus
  architecture and WHY/trade-offs.
- **Decision ladder:** deterministic (when sensible, not rigid) → classifier (free or
  local-trained; model tier, owner-in-loop, risk, route, task kind, stack) →
  JEV/Cleff calibrated judge with escalation → pure LLM last. Train classifiers on
  our observability/outcome data; measure and version them; fail closed.
- **Stance:** LLM is expensive but very good; clear ACs, guardrails and verifiers make
  it reliable. Reference: Lauren Tan, *All Code Is Slop (Except Mine)*

## 11. Memory and Open Knowledge (OKF) for Agent and Workshop (owner direction)

Status: owner direction (2026-12-21); recorded in SPEC-H78 (draft) and
`VISION_AND_MVP.md`. Implementation waits for owner approval.

- **Scopes:** session (captured while working, clearable after analysis), project
  (repo-local, shared between agents of the same repo) and user (global, shared across
  repos). Session memory feeds compact preservation and self-improvement.
- **Format:** OKF bundles — markdown files with YAML frontmatter (`type`, `title`,
  `description`, `resource`, `tags`, `timestamp`, plus `scope`, `trace_id`, `status`,
  `generated`), cross-linked, human- and agent-readable, Obsidian compatible.
- **Storage:** a port with a file backend by default (simplicity, git-friendly) and an
  optional DB backend later; roots are configurable and may point to a separate managed
  repo.
- **Lifecycle:** session memory is analyzed by the self-improvement pipeline
  (analyze -> judge -> score -> good/bad -> action items) and useful learnings are
  promoted to project/user memory; low-value session memory is archived and pruned by
  a retention policy. Compact never drops required memory.
- **Stance:** LLM is expensive but very good; memory keeps decisions, stacks and
  learnings readable without depending on code. Reference: Open Knowledge Format
  (https://github.com/open-knowledge-format/open-knowledge-format).

## 12. Overnight dogfood learnings (2026-12-23)

Proposed INTENT/spec items from the 2026-12-23 dogfood analysis:

- **Per-run JSONL record for self-improvement:** emit `{task, executor, model, turns, wall_ms, tool_calls, tokens, verify_cmd, verify_exit, verify_tail_hash, gates_fired{HG:*:n}, judge_verdicts, outcome, failure_class}` to `.storage/receipts/` (JSONL), per SI schema (F10).
- **Ratchet baseline derived from the merge-base:** ratchet baseline must be computed against the merge-base commit, not per-worktree (F6).
- **Provider health + automatic fallback routing:** wire SPEC-H59 quota/routing to dispatch/goal-loop; health check + fallback chain before dispatch, with budget/quota visibility (F4).
- **Goal-loop error surfacing:** surface transport/auth/model errors distinctly (econnrefused/401/429 vs no-final-answer), feed error into next turn, cap consecutive-error abort with reason in goal.json (F2).
- **Env-isolated tests, no process-global env:** isolate env mutation, no process-global env in tests, poison-tolerant locks, mark/serialize env-touching tests (F7).
- **Medallion inside existing sandbox:** Medallion able to run inside an existing sandbox when Bronze is already read-only (self-improvement blocked).
- **verify names the failing check:** `verify` must name the failing check; empty "failing checks" seen during dogfood must be eliminated.
- **JEV output tuning:** tune JEV max_tokens/structured output, keep fail-closed escalate, log every judge pair; cascade rule JEV first, codex for critical paths (F9).
