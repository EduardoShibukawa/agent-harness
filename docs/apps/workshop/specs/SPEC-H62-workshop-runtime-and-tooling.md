---
type: Spec
id: SPEC-H62
title: "Workshop Runtime — Intent to Escalation, Durable State and Code-Mode Tooling"
description: "Defines the workshop runtime behind the orchestrator/ADLC split: intent/spec/task workflow, multi-agent roles, durable event-log state and memory scopes, human escalation and PR review contract, sandboxed code-mode capability API, verification receipts and the first vertical slice."
rag_index: false
tags: [spec, orchestrator, workshop, elixir, state, memory, escalation, code-mode, tooling, adlc]
related:
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/adr/ADR-H10-observability-traces-and-metrics.md
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H60-project-evolution-loop.md
  - docs/specs/SPEC-H59-adaptive-project-harness.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
  - docs/reports/2026-12-16-conversation-decisions-and-open-questions.md
  - docs/reports/2026-12-16-open-questions-round2.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
  - docs/reports/2026-12-16-web-research-addendum.md
created: 2026-12-16T00:00:00Z
updated: 2026-12-16T00:00:00Z
horizon: V2
adrs: [ADR-H07, ADR-H08, ADR-H09, ADR-H10, ADR-H11, ADR-H12]
status: active
delivery: implemented-unverified
acs:
  AC-1: "The intent-to-escalation workflow defines roles (intent clarifier/design agent, implementer, verifier, reviewer/integrator, docs, retro), states including intent_understood and JUDGE PASS before tasks_defined, transitions, owners, bounded retries, budgets and terminal states."
  AC-2: "Durable state is an append-only event log plus derived state (SQLite WAL first), scoped by intent, epic, task, run, decision and learning; events carry trace_id/span_id when available; workers keep no durable truth in memory, rehydrate a fresh bounded context per task, and redact secrets/PII."
  AC-3: "Escalation triggers and packet fields are defined; every escalation is recorded; irreversible or high-risk actions require an allowed autonomy level and never happen silently."
  AC-4: "The PR review/merge contract is defined: linked intent/spec/task, acceptance criteria and recipes, evidence bound to commit hash, risk class, rollback, small diff, explicit review question, bounded review queue, CI required checks and auto-merge eligibility per SPEC-H64."
  AC-5: "Code-mode tooling exposes a versioned capability API with scopes and receipts; code runs in a sandbox isolated from the main BEAM with CPU/memory/time limits, no network by default, worktree-restricted filesystem and no secrets; read is separate from mutating/exec capabilities."
  AC-6: "Verification uses deterministic hkit gates and receipts; Elixir-specific feedback (type checker/warnings-as-errors, typespecs, doctests, ExUnit) and eval tasks measuring Elixir agent quality and token savings are defined."
  AC-7: "The dream/evolution loop reads the event history (including post-merge outcomes) to propose guardrails, skills or core issue drafts with provenance per SPEC-H60 and never edits the core or opens a PR by itself."
  AC-8: "A first vertical slice validates durable state, supervisor restart, failure injection, retry/timeout/escalation, Rust CLI call, sandboxed code-mode API and intent/design/JUDGE gate before scaling or enabling auto-merge."
---

# SPEC-H62 — Workshop Runtime: Intent to Escalation, Durable State and Code-Mode Tooling

> **Status:** Accepted for MVP scope (2026-12-16, round 4). Working name: **workshop/oficina**
> (not "software factory").

## 1. Context

- [SPEC-H61](../../orchestrator/specs/SPEC-H61-orchestrator-adlc.md) fixes the layers and trust rules.
- [ADR-H08](../../../adr/ADR-H08-elixir-workshop-runtime.md) chooses Elixir directly for
  `projects/orchestrator/` and Rust for the deterministic harness; integration is
  CLI/JSON via Port.
- [ADR-H09](../../../adr/ADR-H09-vertical-slice-architecture.md) requires vertical slices and
  makes deviations performance-only with a written reason.
- Human-readable code matters: if a human cannot understand the code at the level needed
  to change it safely, it is slop even if agents wrote all of it. Comments explain why;
  guidance that can be enforced belongs in a check or API.

## 2. Scope

In scope:
- Workflow for owner-created intent/spec/tasks through automatic execution, verification
  and human escalation.
- Roles and independent verification/review.
- Durable event log, derived state, memory scopes and long-session recovery.
- Human escalation packets and the PR review contract.
- Code-mode capability API, sandbox governance, receipts and token-saving result rules.
- First vertical slice and evaluation criteria.

Non-goals:
- A custom database, distributed cluster or multi-node store in the first slice.
- A single agent that does every role, or a free-form REPL with unrestricted access.
- Automating a bad loop: auto-merge or factory triggers before the inner loop is measured.
- Moving existing harness files (ADR-H07 is accepted; existing paths stay unchanged).
- Automatic core edits or PRs/issues from dream/evolution without approval; PRs opened by the reviewer/integrator for JUDGE-approved tasks are allowed (SPEC-H60 rules stand).

## 3. Workflow and roles

States (names to confirm in implementation):
`intent_intake -> intent_understood -> design -> requirements -> judge -> tasks_defined
-> task_ready -> running -> verifying -> review -> (done | failed | cancelled)` with
bounded re-entry from verify or review to running and from judge back to design/intent.
`escalated` is a waiting state reachable from intent/design/judge/running/verifying/
review; a human answer moves it back or to `closed` (cancel/reject). Only done, failed,
cancelled and closed are terminal. Tasks are not materialized or dispatched before
JUDGE PASS (ADR-H12); every transition is an event; every task has an attempt cap, token
budget and deadline.

Roles (start small; specialized stage cards in SPEC-H65):
1. **Intent clarifier / planner:** understands the initial intent completely (may have
   sparse or rich context), asks questions, records `intent_contract` (goal, users,
   context, constraints, success, non-goals, assumptions, open questions). Does not start
   design while a blocking intent question is open.
2. **Design agent:** starts after intent is understood; produces design, FR/NFR, stack,
   milestones, draft task breakdown with ACs/recipes (SPEC-H66), and answers every open
   question; submits the design packet to JUDGE. It asks the human instead of guessing.
3. **Implementer:** works in an isolated worktree/sandbox with a fresh context built
   from the task, relevant decisions and file pointers. It runs checks early; fast
   watch/hot-reload feedback is a dev aid, not acceptance evidence.
4. **Verifier:** runs deterministic gates and AC recipes, collects receipts; does not
   accept the implementer's claim. Independent context.
5. **Reviewer / integrator:** checks spec fit, design, risk class and diff; opens or
   updates the PR with the review contract; never the same session as the implementer.
6. **Docs:** updates task-scoped docs/checks links/frontmatter/INDEX; consumes Tucupi
   via CLI/MCP when available (SPEC-H65 §4).
7. **Retro / dream:** reads the event log and post-merge outcomes; proposes learnings/
   guardrails through SPEC-H60.

A recurring failure is a harness/process bug first: fix the gate, context or tool.
Use fewer roles/skills before adding more; every role must justify its cost.

## 4. Durable state and memory

- **Event log:** append-only records of intents, intent contracts, design packets, FR/NFR,
  JUDGE verdicts, tasks, dispatches, tool/action receipts, verifier results, review
  decisions, merge outcomes, escalations, human answers, trace_id/span_id when available
  and budget events. Immutable IDs and timestamps; no update-in-place for history.
- **Store:** SQLite in WAL mode for the first slice; derived current-state tables can be
  rebuilt from events. Decided: a configured absolute path defaulting to the main
  checkout's `.storage/orchestrator/state.db` plus `-wal`/`-shm` sidecars (resolve the
  main checkout via git common dir/config, not per-worktree relative);
  `synchronous=NORMAL`, `busy_timeout=5000`, `BEGIN IMMEDIATE`, short write
  transactions and one writer process; no Oban in the first slice.
- **Reload after restart:** a worker or orchestrator crash must not lose acknowledged
  work. Rebuild state from the store, then resume or mark terminal with a reason.
- **Fresh context per task:** do not carry the whole conversation. Build a compact
  context from the task, spec, decisions, recent failures and code pointers. Long
  sessions persist summaries and decisions, not raw transcripts.
- **Memory scopes:** intent (goal, constraints, acceptance), epic (outcome),
  task (scope, dependencies, attempts), run (model, profile, receipts), decision
  (chosen path, alternatives, evidence), learning (reusable rule with provenance).
- **Hygiene:** redact secrets/PII before durability through the existing
  `hkit_data.medallion.redact_text` exposed as a thin `hkit-redact` CLI capability (no
  duplicated secret patterns in Elixir); Bronze sources remain read-only; derived
  runtime data stays out of git (`.storage/` by default).

## 5. Human escalation and PR review contract

Escalate when:
- intent/spec is ambiguous, contradictory or has missing acceptance criteria;
- a permission/secret/irreversible action or security risk needs owner approval;
- repeated failure reaches the attempt cap or loop guard trips;
- token/time budget is exceeded or required checks cannot run;
- agents disagree on a design/risk decision that the spec does not settle.

Escalation packet: one decision question, short summary, linked spec/task, evidence and
receipts, diff/artifacts, paths tried, risk, rollback and deadline. Escalation is a
recorded state, not a chat ping without context. The human answer becomes an event; work
resumes or closes explicitly.

PR contract for human review:
- link intent/spec/design/task, FR/NFR/milestone and the acceptance criteria closed (with
  recipe/evidence for each AC);
- risk class (critical/high/medium/low) and required review tier per SPEC-H65;
- short "what changed / why / risk / rollback";
- evidence: commands run, receipt hashes bound to the commit/tree, trace_id, screenshots/
  video/trace for UI (SPEC-H66 §3.1);
- small diff, one concern per PR;
- one explicit review question; no wall of generated prose;
- review queue is bounded; humans review judgment, not mechanics;
- AI/JEV review findings must be real and actionable; no pedantic noise.

Autonomy L1-L4 and risk classes from SPEC-H61 apply: human gates remain until measured
outcomes support raising autonomy. CI required checks and auto-merge policy are in
SPEC-H64; auto-merge and automatic triggers require a reliable inner loop and W2+
owner approval.

Initial tuning defaults (owner round 2; change only with a recorded decision):
ambiguous/incomplete/conflicting intent and missing acceptance criteria always escalate;
low risk 3 attempts / 30 min, medium risk 2 attempts / 60 min, high risk requires human
approval before the effect and then 1 attempt; bound the open escalation queue (for
example 5) and pause dispatch when it is full. MVP starts at L1 for critical/high risk
and L2 for normal code; V1 moves high to L2 with human approval and never auto-merge;
low-risk L3 auto-merge only after W2 + owner approval (SPEC-H64). Tune caps from
escalation rate, false escalations, attempts, reverts and time-to-human.

## 6. Code-mode tooling and governance

- **Capability API:** versioned functions over the harness, for example file search/read/
  write, diff, checks/verify, task/state query, receipts. Each capability declares input/
  output schema, scope, timeout, side effects and receipt format. Docs are short and
  machine-readable for the model.
- **Two front doors, one contract:** a single capability call (CLI/JSON/tool call) and a
  code-mode script calling the same API. The agent writes a small program, the runtime
  executes it and returns a compact result. Full output is stored as an artifact and
  referenced by ID to save tokens.
- **Read before write/exec:** the first slice exposes read-only and query capabilities.
  Write/execute capabilities are separate scoped grants with approval rules; shell is
  not exposed as arbitrary free execution.
- **Sandbox:** never `Code.eval_string` untrusted model code in the main BEAM. Run in a
  separate OS process or container with CPU/memory/time limits, network off by default,
  filesystem limited to the task worktree, no secrets in env/args, process-group kill on
  timeout, and no dynamic atom creation from untrusted strings. This mirrors the
  Gauntlet lesson: generated code is executed outside the harness VM. First slice: host
  starts a separate OS-process Elixir runner and talks JSON-lines over stdio; the model
  script is restricted Elixir evaluated only inside that runner; the host validates
  every capability request. OS enforcement: macOS `sandbox-exec` (deprecated but
  available) plus `setrlimit`/ulimit (no cgroups); Linux `bubblewrap`/`nsjail` plus
  cgroups via MuonTrap; use MuonTrap or an equivalent wrapper for process-group kill on
  timeout (closing a Port alone does not kill the child group). No secrets, no network.
  Kettlecorn (WASM) is experimental and not the default.
- **Governance and audit:** every call/effect records actor, task, capability, arguments
  digest, scope, result status and receipt. Idempotency keys for effects; dry-run where
  possible; retries bounded.
- **Code-mode evaluation:** measure tokens per task, success rate, attempts and time
  against single capability calls. Keep code mode only where it clearly wins.
- **Developer/agent feedback:** Elixir compile with warnings-as-errors, Elixir 1.20 type
  checker, typespecs, doctests/ExUnit, optional Dialyzer, ElixirLS MCP/compile-time
  intelligence and Tidewave-style runtime introspection. External `project_eval` is
  powerful; treat it as privileged and never as the default agent sandbox.

## 7. Verification, metrics and learning

- Deterministic gates stay in hkit/Rust: build, tests, lint/format, ratchet, contract,
  layered verification; receipts bound to artifact hash. No marker files or self-reports.
- Optional layers: runtime evidence (feature map/screenshots/video), property/fuzz,
  formal models for properties that need them; not the first gate everywhere.
- Metrics per model x profile x task class and per intent: success rate, tokens per
  verified change, verification share of tokens, retries, escalations, time-to-human,
  revert/follow-up fixes and cost. Revert rate alone is incomplete; authoritative metric
  dictionary is SPEC-H63 and CI/CD/risk/docs additions are SPEC-H64/65/66.
- Guardrails stay on in every profile. Learning flows through SPEC-H60 with provenance;
  post-merge failures become regression tests/evals and next-session context; clean up
  deprecated examples too ("code is memory").

## 8. First vertical slice (owner-approved direction)

One Mix application (`workshop`) in `projects/orchestrator/`, single app with vertical
slices (no umbrella, no Phoenix first), Elixir 1.20.5 + OTP 29.2. Tasks are detailed in
the [Round 2 report](../../../reports/2026-12-16-open-questions-round2.md) §4:
0. **T0 repo contract:** amend CONVENTIONS B9/B10 for `projects/<name>/AGENTS.md` and
   README, add `projects/` to `ARCHITECTURE.md` and `AGENTS.md`, update the ADR range
   and add Elixir/Erlang tools + test task to `mise.toml`; do before T1.
1. **T1 skeleton:** Mix app (`workshop` under `projects/orchestrator/`), VSA slice
   folders, `AGENTS.md`, README, `mise` tasks, warnings-as-errors and ExUnit in CI;
   pin/verify Elixir 1.20.5 + OTP 29.2.
2. **T2 state:** SQLite event log + derived task view, redaction through `hkit-redact`
   (existing `redact_text` via Port), restart recovery; tests for kill/restart with no
   lost acknowledged event.
3. **T3 supervisor:** one worker per task, bounded retry/timeout, failure injection,
   attempt-cap escalation; no durable truth in memory.
4. **T4 capability + harness:** versioned read-only capability API, single-call path,
   `hkit` CLI via Port/JSON with a receipt bound to the artifact hash; explicit-trigger
   fast-check capability (compile/type/lint/focused test) that returns actionable
   diagnostics and emits edit/first-signal events for `time_to_first_signal_p95`
   (watch/hot-reload output is never acceptance evidence; SPEC-H66 §3.2).
5. **T5 code-mode sandbox:** separate OS-process Elixir runner, JSON-lines protocol,
   restricted Elixir script, OS sandbox (macOS `sandbox-exec` + rlimits; Linux
   `bubblewrap` + cgroups/MuonTrap), one read-only code-mode script path; denial tests
   for filesystem, network and env secrets; token/attempt comparison with the
   single-call path.
6. **T6 demo:** intent intake -> `intent_contract` -> design packet (design/FR/NFR/stack/
   milestones/draft tasks/AC recipes) -> JUDGE PASS -> task materialization -> worker ->
   verify receipt -> induced failure -> escalation packet -> recorded human answer
   (resume or close) -> PR opened and human merge recorded (no auto-merge); fast-check
   events and metrics captured. Keep code mode only if median total tokens per verified
   task are <=70% of the single-call baseline and success rate is within 5 points;
   otherwise drop it.
7. **T7 Elixir eval kit:** Gauntlet-like tasks from T2-T6 plus Gauntlet core as an
   external baseline; run per model x profile x role; record pass@1, pass@repair,
   attempts, tokens and time.

Exit criteria: no lost state after kill/restart; intent contract + design packet + JUDGE
PASS precede task materialization; escalation packet contains the needed evidence;
code-mode sandbox blocks filesystem escape/network/env secret access; tokens and
verification share measured against the single-call path; explicit-trigger fast-check
works and emits first-signal events; human merge is recorded; no auto-merge.

## 9. Acceptance Criteria

- **AC-1:** Workflow, roles, states, owners, bounded retries and terminal states defined.
- **AC-2:** Event-sourced durable state and memory scopes as in section 4, with
  redaction, restart recovery and fresh context per task.
- **AC-3:** Escalation triggers/packet defined and recorded; high-risk actions gated.
- **AC-4:** Human PR review contract defined as in section 5.
- **AC-5:** Code-mode capability API and sandbox rules as in section 6.
- **AC-6:** Verification/eval/tooling defined as in sections 6-7.
- **AC-7:** Dream loop reads history and proposes per SPEC-H60 without core edits.
- **AC-8:** First vertical slice meets the exit criteria before scale/auto-merge.

## 10. Open questions

> **Resolved 2026-12-16 (round 4):** Q8, Q13, Q14, Q15 and the design packet/JUDGE rubric — see [MVP decisions](../../../reports/2026-12-16-open-questions-round4-mvp-decisions.md). Items marked ESCALATE there still need the owner.

Answered (round 2): service shape, app shape, SQLite path/PRAGMAs, sandbox, escalation
defaults, Elixir baseline/eval, dream ownership, first slice and creation trigger. See
[Open Questions Round 2](../../../reports/2026-12-16-open-questions-round2.md).

Round 3 additions: intent-first design/JUDGE gate (ADR-H12), trace/event fields and
metrics (SPEC-H63), CI/CD/auto-merge/setup (SPEC-H64), risk/JEV/specialized agents/docs
role (SPEC-H65), AC recipes/DoD (SPEC-H66).

Still open: exact capability API names/signatures/versioning and error format (Q8;
first-slice script language is frozen as restricted Elixir in the sandboxed runner);
daily Orca scout bot (Q13); dream scheduling (Q14); final doc acceptance after the
validation worker reports (Q15); design packet/JUDGE rubric details and JEV endpoint
(SPEC-H65 §8, SPEC-H66 §9).
