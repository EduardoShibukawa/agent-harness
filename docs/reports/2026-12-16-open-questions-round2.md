---
type: Report
title: "Open Questions Round 2 — Owner Answers, Research and First-Slice Tasks (2026-12-16)"
date: 2026-12-16
status: reference
rag_index: false
tags: [decisions, open-questions, adlc, workshop, elixir, sqlite, sandbox, escalation, eval, dream]
related:
  - docs/reports/2026-12-16-conversation-decisions-and-open-questions.md
  - docs/reports/2026-12-16-elixir-and-llm-coding.md
  - docs/adr/ADR-H07-multi-project-and-adaptive-harness.md
  - docs/adr/ADR-H08-elixir-workshop-runtime.md
  - docs/adr/ADR-H09-vertical-slice-architecture.md
  - docs/specs/SPEC-H61-orchestrator-adlc.md
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
---

# Open Questions Round 2 (2026-12-16)

Owner answers to the 15 questions in
[Conversation Decisions and Open Questions](2026-12-16-conversation-decisions-and-open-questions.md),
with the requested research, recommendations and the task list that unblocks
`projects/orchestrator/`. Nothing is implemented and no files were moved yet.

## 1. Owner answers

1. **ADLC meaning:** agentic development lifecycle, also called agentic SDLC.
   Working name for the runtime stays **workshop/oficina**; path stays
   `projects/orchestrator/` unless changed later.
2. **Create `projects/` when specs and tasks are defined.** Specs are in SPEC-H61/62;
   the first-slice tasks are defined in section 4 below. Physical creation follows the
   validation of this design set.
3. **Service shape:** one Elixir/OTP service (supervised application) first. Scripts
   and Orca automations call it through its CLI/API; no separate script-only runtime.
4. **State:** research confirms SQLite for the first single-node version (section 2.1).
   Exact path/schema proposed below.
5. **Sandbox:** research in section 2.2; recommendation: separate OS process with the
   host capability protocol, OS sandbox (macOS `sandbox-exec`, Linux `bubblewrap`), no
   network, no secrets. Kettlecorn (WASM) is experimental and not the default.
6. **Elixir app shape explained in section 2.3.** Recommendation: one Mix application
   with vertical slices, not an umbrella.
7. **Escalation:** recommendations in section 3; initial caps are tunable, and
   ambiguous/incomplete requirements always escalate.
8. Not answered yet: exact capability names/signatures and code-mode docs format.
9. **Model/eval research:** section 2.4.
10. **Baseline research:** Elixir 1.20.5 + OTP 29.2; warnings-as-errors required,
    Dialyzer optional in the first slice (section 2.5).
11. **First slice approved:** the Elixir workshop slice (SPEC-H62 §8); tasks in
    section 4.
12. **Dream ownership:** section 3.2 — harness supplies deterministic data/evidence;
    the Elixir orchestrator runs the dream/retro role.

Still open: 8 (API surface details), 13 (daily Orca scout bot), 14 (dream scheduling),
15 (final doc acceptance after validation).

## 2. Research answers

### 2.1 SQLite event log and state (Q4)

- SQLite WAL fits one writer process with concurrent readers on one host. It is not a
  multi-node store: WAL shared-memory readers must be on the same machine, and only
  one writer exists per database file. Move to PostgreSQL only when more than one
  active writer node/process needs the same authoritative log.
- Use `journal_mode=WAL`, `synchronous=NORMAL`, `busy_timeout=5000`, `foreign_keys=ON`
  and `BEGIN IMMEDIATE` for write transactions. Keep write transactions short (never
  hold the write lock over a slow model/HTTP call). Persist the whole directory so
  `-wal` and `-shm` sidecar files survive restarts; back up with SQLite's backup API
  or `VACUUM INTO`.
- Schema proposal: `events(event_id INTEGER PRIMARY KEY AUTOINCREMENT, stream_id,
  version, type, payload JSON, created_at)` with unique `(stream_id, version)` and an
  index on `stream_id, event_id`; derived views (task state, inbox) are rebuildable
  projections with a projection version. Redaction happens before insert. No event
  deletion in the first year; snapshots only if replay becomes slow.
- Path proposal: a configured absolute path, defaulting to the main checkout's
  `.storage/orchestrator/state.db` plus sidecars (resolve the main checkout via git
  common dir/config, not a per-worktree relative path). Exqlite or the Ecto SQLite3
  adapter are enough; Oban (which now supports SQLite) is optional and not needed in
  the first slice — the supervision tree and the event log are the queue.
- Sources: SQLite WAL docs (https://www.sqlite.org/wal.html), flux concurrent
  event-store rules
  (https://github.com/codewandler/flux/blob/main/docs/designs/event-store-concurrent-use.md),
  Loco production SQLite PRAGMAs
  (https://loco.rs/docs/how-to/run-sqlite-in-production).

### 2.2 Sandbox for code mode (Q5)

- Never run untrusted model code with `Code.eval_string/3`, `Code.eval_file/2`,
  `Code.eval_quoted/3`, `file:script/1,2` or `file:eval/1,2` in the main BEAM (EEF
  Security WG: https://security.erlef.org/secure_coding_and_deployment_hardening/sandboxing).
- Recommended first-slice design: the host starts a **separate OS process** (sandboxed
  runner) with a JSON-lines capability protocol on stdin/stdout. The model script calls
  injected capability functions; the runner sends requests to the host, which validates
  each request against the capability schema and executes it (harness/read-only first).
  The runner needs no network socket and no secrets.
- OS isolation: macOS `sandbox-exec` (deprecated but available; Seatbelt profile, same
  mechanism family as the hkit Bronze jail) plus `setrlimit`/ulimit for CPU/memory
  because macOS has no cgroups; Linux `bubblewrap`/`nsjail` plus cgroups (MuonTrap) for
  memory/CPU; container/VM when a full Linux toolchain is needed. Document what is
  actually enforced on each OS. Add env scrubbing, worktree-only filesystem, wall
  timeout, process-group kill (closing a BEAM Port alone does not kill the child group;
  use MuonTrap or an equivalent wrapper), no dynamic atom creation from input, and no
  secrets in env or args. Credentials belong to the host, not the sandbox.
- Do not expose arbitrary shell in the first slice. Read/query capabilities first;
  write/exec are separate scoped grants with approval.
- First-slice script language (freezes Q8's fallback): the runner is an Elixir
  escript/release in a separate OS process; the model script is a restricted Elixir
  script evaluated only inside that sandboxed runner (never in the main BEAM), and
  capability calls go over JSON-lines stdio to the host. Revisit only with measured
  need.
- Kettlecorn (https://github.com/mjrusso/kettlecorn) runs untrusted Elixir/Erlang in
  Wasmtime with OTP 29/Elixir 1.20, private filesystem, network off and memory/fuel
  limits. It is experimental and needs Wasmtime component-model threading; track it,
  do not make it the default.
- Sources: MuonTrap sandboxing notes (https://muontrap.hexdocs.pm/readme.html),
  EEF sandboxing page above, Kettlecorn README/docs.
- First slice: one read-only code-mode capability plus one single-call capability path;
  exit test must prove filesystem escape, network and env secret access are blocked.

### 2.3 Single Mix app vs umbrella (Q6 explained)

- A **single Mix application** has one `mix.exs`, one supervision tree, one dependency
  set and one release. Vertical slices are just feature modules/contexts inside it
  (for example `Workshop.State`, `Workshop.Tasks`, `Workshop.Capabilities`,
  `Workshop.Escalation`), each with a small public API and tests beside it. Shared
  contracts stay in a tiny kernel; slices never call each other's internals.
- An **umbrella** is several Mix applications under `apps/` sharing configuration,
  dependencies, build cache and lock file. It is not real decoupling: child apps can
  still call internals, and the official docs warn they share config/dependencies and
  may become the wrong choice. It fits multiple deployables/releases, different
  dependency sets or team ownership — not a single OTP service organized by feature.
- Community guidance is to prefer contexts in one app and use an umbrella only for a
  real deployment/dependency boundary; single app also keeps the option to split later
  open, while undoing an umbrella is harder.
- Recommendation: one Mix app (`workshop`) with vertical-slice folders/contexts and
  adapter boundaries for `hkit` CLI, SQLite and the sandbox runner. No Phoenix/web,
  no umbrella, no one-Mix-app-per-slice.
- Sources: official Mix docs on umbrella projects
  (https://mix.hexdocs.pm/Mix.Project.html), Elixir dependencies and umbrella guide
  (https://elixir.hexdocs.pm/main/dependencies-and-umbrella-projects.html), Elixir
  Forum "What's wrong with Umbrella Apps?"
  (https://elixirforum.com/t/what-s-wrong-with-umbrella-apps/49585).

### 2.4 Model and eval for Elixir (Q9)

- Public claims for Elixir are positive but contested. AutoCodeBench/Dashbit report
  97.5% any-model solve and 80.3% Claude Opus 4 on Elixir, but the benchmark is
  criticized (translated Python tasks, unverified tests, easy low-resource problems;
  the lead mostly disappears on the hard subset). The "Language Is the Prompt" paper
  reports 87.4% Pass@1 on Suite B; treat it as a signal, not proof of OTP ability
  (https://dashbit.co/blog/why-elixir-best-language-for-ai,
  https://autocodebench.github.io/,
  https://github.com/ai-driven-office/language-is-the-prompt).
- Gauntlet is the useful execution-graded reference: hidden ExUnit suites, OTP tasks
  plus 500 stdlib knowledge probes. The first DeepSeek V4 Flash `core` run had
  pass@1 33.3% and pass@repair 57.6% (https://github.com/oshlabs/gauntlet).
- Recommendation: build our own small Gauntlet-like task set from the workshop slices
  (event log, supervisor restart, Port/JSON to `hkit`, escalation packet, sandbox
  denial) in addition to running Gauntlet core; evaluate per model x profile x role,
  not one global score. Track pass@1, pass@repair, attempts, tokens and time.
- Tools: ElixirLS MCP (v0.29.0, six compiler-powered tools: definitions, environment,
  docs, dependencies, implementations, type info) is read-only and suitable as default
  developer feedback. Tidewave/`project_eval` is runtime code execution: powerful and
  privileged, never the sandbox default. Keep evaluation in CI/opt-in runs; re-run
  when a model or profile changes.
- Model/provider choice stays open until measured. At least two model families should
  be evaluated so verifier/reviewer can differ from the implementer.

### 2.5 Elixir/OTP baseline (Q10)

- Current (December 2026): Elixir **1.20.5** (the 1.20 line; 1.20.0 released
  2026-06-03) and Erlang/OTP **29.2** (released 2026-12-09). Elixir 1.20 requires
  OTP 27+ and is compatible with OTP 29; Elixir 1.21 is upcoming (more type narrowing,
  https://elixir-lang.org/blog/2026/11/10/inference-narrowing-reverse-arrows/).
- Elixir 1.20 is gradually typed and reports inferred types and verified bugs without
  annotations (https://elixir-lang.org/blog/2026/06/03/elixir-v1-20-0-released).
- Gate proposal: `mix compile --warnings-as-errors`, typespecs for public slice APIs,
  doctests and ExUnit for pure state transitions. Dialyzer stays optional in the first
  slice (slow lane), then decide after the slice whether to make it required.
- Sources: https://github.com/elixir-lang/elixir/releases/tag/v1.20.0,
  https://www.erlang.org/versions, https://www.erlang.org/news/188.

## 3. Recommendations

### 3.1 Escalation policy (Q7)

Start with these defaults; tune them from measured escalations and reverts. Every
change to a cap is a recorded decision, never silent.

- **Always escalate (no retry):** ambiguous, contradictory or incomplete intent/spec;
  missing acceptance criteria; permission, secret, security or irreversible action;
  change outside the agreed task/spec; required check cannot run; budget exhausted;
  human approval needed for risky/high-impact work.
- **Initial caps:** low risk (docs/tests/read-only): 3 attempts, 30 min, small token
  budget; medium risk (one slice code): 2 attempts, 60 min, medium token budget; high
  risk (auth, payments, migrations, deletes, deploy): human approval before the effect,
  then 1 attempt, 60 min. No automatic retry past a cap — escalate instead.
- **Review queue:** bound it (for example 5 open escalations). When full, stop new
  dispatch and route to the human queue; do not silently drop work.
- **Packet:** one decision question, options, recommendation, summary, linked
  spec/task, receipts/evidence, diff, paths tried, risk, rollback and deadline. The
  human answer is an event that resumes or closes the task.
- **Autonomy mapping:** start L1 for high-risk work and L2 for normal code (agents
  implement and verify; human merges). L3 (auto-merge low-risk after evidence) and L4
  only after the inner loop is measured. Start metrics: escalation rate, false
  escalation rate, attempts per verified task, reverts and time-to-human.

### 3.2 Dream ownership (Q12)

Yes — the harness should own the deterministic part, but the dream loop itself belongs
to the Elixir orchestrator as a **retro/dream role/context**:

- The deterministic side stays in the harness: existing `data-ml`/`hkit` code reads,
  mines and redacts evidence, runs checks and produces receipts and core issue drafts;
  it doesn't call a model or schedule itself. `hkit` must never read `state.db`.
- The Elixir orchestrator reads its own event log and passes evidence to harness
  capabilities, then a model (the dream role) proposes guardrails, skills or core issue
  drafts with provenance per SPEC-H60.
- First behaviour stays `--once`; no daemon, no core edits, no PR by the dream loop.
  Scheduling via Orca automation is a separate approval (question 14).
- This keeps the model out of the Rust core and keeps the event log as the source of
  truth for both the loop and its validation.

## 4. First-slice tasks (unblocks creating `projects/orchestrator/`)

Approve/validate these before building. Order is dependency order; each task is a
small vertical slice with tests beside behaviour.

0. **T0 — repo contract:** amend CONVENTIONS B9/B10 to allow `projects/<name>/AGENTS.md`
   and README (keeping docs in `docs/`), add `projects/` to `ARCHITECTURE.md` and the
   `AGENTS.md` map, update the ADR range, and add Elixir/Erlang tools plus the Elixir
   test task to `mise.toml`. Do this before T1.
1. **T1 — skeleton:** one Mix app `workshop` under `projects/orchestrator/`, Elixir
   1.20.5 + OTP 29.2 (pin in `mise.toml` and verify at T1), `AGENTS.md`, README, `mise`
   tasks, warnings-as-errors and ExUnit in CI; empty slice folders with public APIs; no
   Phoenix, no umbrella.
2. **T2 — state slice:** SQLite event log + derived task view; redaction before insert
   through a thin `hkit-redact` CLI over existing `hkit_data.medallion.redact_text`
   (called via Port; no secret patterns duplicated in Elixir); restart recovery; tests
   for append, projection rebuild and kill/restart with no lost acknowledged event.
3. **T3 — task supervisor slice:** one supervised worker per task, bounded
   retry/timeout, failure injection, attempt-cap escalation; no in-memory durable truth.
4. **T4 — capability + harness slice:** versioned read-only capability API, single
   capability call, `hkit` CLI invoked through a Port with JSON and an immutable
   receipt bound to the artifact hash.
5. **T5 — code-mode sandbox slice:** separate OS-process Elixir runner with the
   JSON-lines capability protocol and restricted Elixir script; OS sandbox (macOS
   `sandbox-exec` + rlimits; Linux `bubblewrap` + cgroups/MuonTrap), one read-only
   code-mode script path; tests prove filesystem/network/env-secret denial; measure
   tokens and attempts against the single-call path.
6. **T6 — demo and exit:** intent -> task -> worker -> verify receipt -> induced
   failure -> escalation packet -> recorded human answer (resume or close); capture
   token/verification metrics. No auto-merge. Keep code mode only if median total tokens
   per verified task are <=70% of the single-call baseline and success rate is within 5
   points; otherwise drop it.
7. **T7 — Elixir eval kit:** Gauntlet-like tasks built from T2-T6 plus Gauntlet core as
   external baseline; run per model x profile x role and record pass@1, pass@repair,
   attempts, tokens and time. No trust claim without this evidence.

## 5. Remaining open questions and validation

- Q8: exact capability names/signatures, versioning and error format remain open; the
  first-slice script language is frozen in section 2.2 (restricted Elixir in the
  sandboxed runner).
- Q13: daily Orca scout bot for AI Engineer talks — still not created; approve only
  after the first slice or as a separate task.
- Q14: dream scheduling cadence/token budget; first behaviour `--once`.
- Q15: mark SPEC-H61/SPEC-H62 accepted after the validation worker reports; ADR-H07 is
  already accepted, with physical creation gated by validation.
- Validation step: a fresh Claude Opus 5.5 worker reviews this design set (ADRs, specs,
  reports, best practices) for contradictions, missing decisions and risky assumptions.

## 6. Validation result (fresh Claude Opus 5.5 worker)

- Worker: fresh Orca terminal session with `claude-opus-5-5`, effort high, 2026-12-16.
  Verdict: **accept with fixes**; no relative links broken; no files edited by the worker.
- Blocking fixes applied after the review: consistent ADR-H07 Accepted status (with
  physical creation gated by validation); no-daemon rule scoped to dream/self-improvement
  with the workshop OTP service as explicit exception; T0 repo-contract task added
  (CONVENTIONS B9/B10, ARCHITECTURE/AGENTS map, mise Elixir tools); redaction ownership
  fixed to existing `redact_text` via a thin `hkit-redact` capability; `escalated` made a
  non-terminal waiting state with resume/close transitions; T5 script language frozen as
  restricted Elixir in the sandboxed runner; L1-L4 levels and risk classes defined in
  SPEC-H61.
- Non-blocking fixes applied: unknown-model fallback is `local`; tests location clarified
  per stack; MuonTrap/process-group kill and per-OS sandbox enforcement documented;
  state DB path pinned to the main checkout; code-mode keep/drop threshold set (<=70%
  tokens, success within 5 points); SPEC-H60 AC-4 cites Silver/Gold redaction; T7 Elixir
  eval kit added; port-kill and macOS rlimit limits stated.
- Remaining before acceptance: Q8 capability names/signatures/versioning/error format,
  Q13 daily bot, Q14 dream scheduling. SPEC-H61/H62 can move from draft to accepted after
  the owner confirms these changes (Q15).
