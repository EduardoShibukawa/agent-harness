# ADR-H08: Elixir Workshop Runtime, Durable State and Code-Mode Tooling

- **Status:** Accepted (owner decision, 2026-12-16)
- **Related:** [ADR-H07](ADR-H07-multi-project-and-adaptive-harness.md),
  [ADR-H09](ADR-H09-vertical-slice-architecture.md),
  [ARQ-H03](../architecture/ARQ-H03-adaptive-harness-intent.md),
  [SPEC-H61](../apps/orchestrator/specs/SPEC-H61-orchestrator-adlc.md),
  [SPEC-H62](../apps/workshop/specs/SPEC-H62-workshop-runtime-and-tooling.md),
  [Lauren Tan reference](../reports/2026-12-16-lauren-tan-reference.md),
  [Elixir and LLM coding](../reports/2026-12-16-elixir-and-llm-coding.md),
  [Decisions and open questions](../reports/2026-12-16-conversation-decisions-and-open-questions.md),
  [Open questions round 2](../reports/2026-12-16-open-questions-round2.md)

## Context

1. ADR-H07 kept the language for `projects/orchestrator/` open. The 2026-12-16
   conversation fixed the requirements:
   - a long-running "workshop" (working name; avoid "software factory") where the owner
     creates intents, specs and tasks with the harness, and agents do the work;
   - a way to escalate blocked, ambiguous, risky or repeated failures to a human;
   - multiple agents with different responsibilities and orchestration;
   - durable state and memory per intent, epic and task so long sessions survive and
     the dream/evolution loop can mine failures;
   - code-mode tooling: the agent executes harness code (search, read, write, checks,
     state) instead of many single tool calls, with governance and token savings;
   - deterministic verification and receipts from the Rust harness.
2. The owner chose **Elixir directly** for the orchestrator. No TypeScript or Python
   prototype for the orchestrator. TypeScript and Python remain where they already are
   (host adapters and `data-ml`).
3. Elixir fits concurrency, supervision, crash isolation, long-running sessions and
   state recovery. It does not make effects deterministic by itself: determinism comes
   from pure state transitions, explicit effects and idempotent commands.
4. Models write Elixir competently for pure/algorithmic code, and the tooling loop has
   improved (Elixir 1.20 gradual typing, warnings, doctests, ElixirLS MCP, Tidewave
   runtime introspection). Evidence is positive but not conclusive for OTP/framework
   work; see the research report and the evaluation requirement in SPEC-H62.

## Decision

1. **Runtime:** `projects/orchestrator/` is an Elixir/OTP application. Rust stays the
   deterministic harness/core (`crates/hkit-core`, `crates/hkit-cli`). Elixir calls Rust
   through the CLI/JSON boundary (Port/subprocess). A NIF is allowed only for a small pure
   function after review; never for guardrails, verification or blocking work.
2. **Workshop flow:** intent/spec -> tasks -> dispatch -> implement -> verify ->
   review -> human/merge -> observe -> learn. Agents execute; humans keep intent,
   judgment, risk and exceptions. Automation triggers and auto-merge turn on only after
   the inner write-verify-revise loop is measured as reliable.
3. **Roles:** start with a small set: planner/spec critic, implementer, verifier,
   reviewer/integrator, retro/dream. Verifier and reviewer are separate from the
   implementer, with fresh bounded context. More roles or skills are added only when a
   measured failure requires them.
4. **Durable state:** an append-only event log plus derived state. Start with SQLite in
   WAL mode (single file, transactional, queryable), not a custom database. Records are
   scoped by intent, epic, task, run, decision and learning. Receipts are immutable.
   Workers keep no durable truth in process memory; after a restart they rehydrate from
   the store. Each task gets a fresh bounded context, not the accumulated chat.
5. **Memory and dream:** summaries, decisions, failures and learnings carry provenance;
   secrets/PII are redacted before storage. The dream/evolution loop reads this history
   to propose guardrails, skills or issue drafts (SPEC-H60); it never edits the core or
   opens a PR by itself.
6. **Escalation:** the orchestrator escalates on ambiguous/conflicting intent or spec,
   missing permission, risk/security, budget/time exceeded, or repeated failure after a
   capped number of attempts. An escalation packet states the exact decision needed,
   summary, evidence/receipts, diff, attempted paths, risk and rollback. Every wait and
   retry is bounded; terminal states are explicit.
7. **Code-mode tooling:** the harness exposes a versioned **capability API** (typed
   functions with docs, schema, scope, timeout and receipt). Agents can call one
   capability or run a small program against the same API in a sandbox, returning a
   compact result. This replaces the earlier "REPL" idea as the main agent tooling
   model; an interactive REPL/console may exist for the owner or debugging, but is not
   the source of truth. See SPEC-H62 for sandbox and permission rules.
8. **Human PR/review contract:** every PR links intent/spec/task, acceptance criteria,
   evidence bound to the commit hash, risk, rollback and one explicit review question.
   Small diffs, one concern per PR, and a bounded review queue. Humans review judgment,
   not mechanics; AI review avoids pedantic noise.
9. **Naming:** working name in docs is **workshop/oficina**; `projects/orchestrator/` is
   kept as the path proposed by ADR-H07. "Software factory" is not the product name.
10. **Metrics before scale:** track success rate, tokens per verified change,
    verification share of tokens, retries, escalations, time-to-human, reverts and
    follow-up fixes. Scale or auto-merge only when the measured inner loop supports it.
11. **Code layout:** every new module in the orchestrator and ADLC follows vertical
    slices (ADR-H09). No layer folders; public slice API stays small.
12. **Service and app shape (owner round 2):** one Elixir/OTP service first; one Mix
    application (`workshop`) with vertical slices, not an umbrella; scripts and Orca
    automations call the service through its CLI/API. Baseline: Elixir 1.20.5 +
    Erlang/OTP 29.2; `mix compile --warnings-as-errors` required, Dialyzer optional
    until after the first slice.
13. **State specifics:** configured absolute path defaulting to the main checkout's
    `.storage/orchestrator/state.db` (plus `-wal`/`-shm` sidecars; not per-worktree),
    WAL mode, `synchronous=NORMAL`, `busy_timeout=5000`, `BEGIN IMMEDIATE`, short write
    transactions, single writer process; Exqlite or Ecto SQLite3 adapter; no Oban in the
    first slice. Move to PostgreSQL only when more than one active writer node needs
    the same log. Redaction goes through `hkit-redact` over existing `redact_text`.
14. **Sandbox specifics:** separate OS process with a JSON-lines capability protocol on
    stdio; OS sandbox (macOS `sandbox-exec`, Linux `bubblewrap`); no network, no secrets,
    worktree-only filesystem, resource limits and process-group kill; read-only
    capability first; never `Code.eval_string` untrusted code in the main BEAM.
    Kettlecorn/WASM is experimental and tracked, not the default.
15. **Dream ownership:** the Elixir orchestrator runs the retro/dream role; the Rust
    harness supplies deterministic mining, redaction, checks and receipts. Dream stays
    `--once`, never edits core or opens a PR.
16. **Escalation defaults:** ambiguous/incomplete/conflicting intent always escalates;
    initial caps and autonomy mapping are in the round 2 report and are tunable with a
    recorded decision.

## Consequences

- The owner accepts the Elixir trade-offs: smaller AI/SDK ecosystem, dynamic typing,
  fewer familiar patterns in some models, and a new toolchain to maintain. Mitigations:
  small capability API, typespecs, `mix compile --warnings-as-errors`, Elixir 1.20 type
  checker, doctests/ExUnit, optional Dialyzer, ElixirLS MCP/Tidewave-style feedback and
  our own eval tasks.
- Deterministic checks and receipts remain in Rust; Elixir orchestrates processes and
  durable workflow state. Duplicate guard logic in Elixir is forbidden.
- SQLite is enough for the first slice; a move to a multi-node store is a separate
  decision with evidence.
- The first implementation is a vertical slice with exit criteria (SPEC-H62), not a
  full platform. Existing harness paths stay unchanged; `projects/orchestrator/` is
  created after validation of the design set (ADR-H07 accepted).
- The workshop OTP service is the explicit exception to the no-daemon rule; the
  dream/self-improvement loop stays `--once` and never sleeps.
- Redaction uses the existing `hkit_data.medallion.redact_text` through a thin
  `hkit-redact` CLI capability; Elixir never duplicates secret patterns.

## Open questions

Answered in round 2: one OTP service; SQLite path/schema and PRAGMAs; sandbox
approach; single Mix app with vertical slices; escalation defaults; Elixir baseline
and eval; dream ownership; ADLC naming; first slice and creation trigger. See
[Open Questions Round 2](../reports/2026-12-16-open-questions-round2.md).

Still open: exact capability API names/signatures/versioning and error format (Q8;
first-slice script language frozen as restricted Elixir in the sandboxed runner); daily
Orca scout bot (Q13); dream scheduling (Q14); final doc acceptance after the validation
worker reports (Q15), and the first-slice implementation itself.
