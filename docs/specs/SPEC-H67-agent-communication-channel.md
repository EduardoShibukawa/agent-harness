---
type: Spec
id: SPEC-H67
title: "Execution Broker — closed-registry host for shimmed agents (replaces Orca-terminal escape)"
description: "A small owner-run host that accepts a fixed set of job kinds from shimmed agents and returns receipts. Replaces the Orca-terminal shim-escape route for sandbox/code-mode proofs."
rag_index: false
tags: [spec, broker, sandbox, code-mode, workshop, adlc, v1, e2, e3]
adrs: [ADR-H08]
related:
  - docs/specs/SPEC-H62-workshop-runtime-and-tooling.md
  - docs/specs/SPEC-H63-observability-traces-and-metrics.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
created: 2026-12-18T00:00:00Z
updated: 2026-12-18T00:00:00Z
horizon: V1
status: draft
supersedes: [SPEC-H62/T17]
resolves: [E2, E3]
acs:
  - id: AC-1
    kind: sandbox
    statement: "A request with an unknown job kind, or with cmd/argv/env fields, is denied with CHANNEL_JOB_DENIED and nothing executes."
    recipe: "mix test test/workshop/channel/registry_test.exs"
    oracle: "denial event present; no runner spawned (orphan_process_count=0)"
  - id: AC-2
    kind: sandbox
    statement: "sandbox.denial_suite from a worktree whose tree hash differs from the pinned trusted tree is denied."
    recipe: "mix test test/workshop/channel/trusted_tree_test.exs"
    oracle: "fixture worktree with edited denial_test.exs -> CHANNEL_UNTRUSTED_TREE"
  - id: AC-3
    kind: sandbox
    statement: "A job whose resolved worktree is not a registered worktree of the repo, or resolves to a Bronze path, is denied."
    recipe: "mix test test/workshop/channel/worktree_test.exs"
    oracle: "symlinked dir -> ~/.claude/projects -> deny + event"
  - id: AC-4
    kind: cli
    statement: "A shimmed agent shell running `orca terminal create/send/split` with a command is denied by HG-ORCA-TERMINAL-ESCAPE."
    recipe: "cargo test -p hkit-core shell_policy"
    oracle: "exit 2 + hint; owner override per session allows it"
  - id: AC-5
    kind: sandbox
    statement: "A request without a valid per-dispatch token, or a replayed one, is denied."
    recipe: "mix test test/workshop/channel/token_test.exs"
    oracle: "deny; token not present anywhere under the repo tree"
  - id: AC-6
    kind: trace
    statement: "Redactor failure rejects the message; nothing is persisted or delivered."
    recipe: "mix test test/workshop/channel/redaction_test.exs"
    oracle: "fault-injected hkit-redact -> CHANNEL_REDACT_FAILED; log unchanged"
  - id: AC-7
    kind: trace
    statement: "A canary secret in a payload is absent from the event log, live reply and OTLP export."
    recipe: "mix test test/workshop/channel/redaction_test.exs"
    oracle: "real hkit-redact canary probe"
  - id: AC-8
    kind: sandbox
    statement: "Acknowledged requests survive host kill/restart and complete once."
    recipe: "mix test test/workshop/channel/durability_test.exs"
    oracle: "kill -9 during job -> lost_ack_events=0, exactly one receipt"
  - id: AC-9
    kind: sandbox
    statement: "Queue full returns CHANNEL_FULL to the sender; no silent drop."
    recipe: "mix test test/workshop/channel/queue_test.exs"
    oracle: "fill to bound+1 -> error + event"
  - id: AC-10
    kind: sandbox
    statement: "The real-branch denial suite run through the broker on the pinned tree yields 9/9 branch=seatbelt and a receipt."
    recipe: "owner-started host; mix test test/workshop/sandbox/denial_test.exs via broker"
    oracle: "receipt verdict=PASS, tests_run=9, git_sha + tree hash bound"
  - id: AC-11
    kind: trace
    statement: "workshop.channel spans carry only H63 §2.3 allowlisted attributes and parent the job's sandbox span."
    recipe: "mix workshop.metrics --json"
    oracle: "span_completeness=1.0; allowlist assertion"
---

# SPEC-H67 — Execution Broker (V1)

> **Status:** Draft. Owner decisions (2026-12-18): dogfooding; V1 = closed-registry execution
> broker (general agent chat and external membership -> V2); host = owner-installed launchd
> user agent; S4 receipt via macOS CI; Orca-terminal guard = deny shimmed agents, owner override
> per session. Review: `docs/reports/2026-12-18-spec-h67-review.md`.

## 1. Problem

Agents run under the hkit Bronze shim (`sandbox-exec`). A shimmed agent cannot run nested
`sandbox-exec` (exit 71), so real-branch sandbox proofs and code-mode need an unshimmed
terminal (Orca terminal). That route lets any agent run arbitrary commands outside Bronze.
This spec replaces that route with a small owner-run execution broker.

## 2. Goals (V1)

1. Shimmed agents request one of N fixed job kinds from an owner-run host; host returns a receipt.
2. No free-form commands: closed job registry (data, owner-reviewed, protected path).
3. Host runs only from a pinned trusted tree (clean checkout at a ref, tree hash matches the
   last `hkit verify` receipt).
4. Identity from UDS peer credentials + per-dispatch single-use token outside the repo.
5. Redact before enqueue; fail-closed on redactor error.
6. Close the Orca-terminal escape with a hook guard.
7. Observability: `workshop.channel` spans and metrics per SPEC-H63.

## 3. Non-Goals (V1)

1. General agent-to-agent chat (reuse Orca mail) -> V2.
2. External agent membership -> V2.
3. Auto-merge; code execution beyond the registry; bypass of Bronze guards.
4. The channel never claims to restrict a truly external (unshimmed) process.

## 4. Design

### 4.1 Transport and store
- Requests/replies are events in the existing H62 single-writer SQLite event log
  (`channel.request/accepted/denied/result`); no separate JSONL store. IDs are host-minted ULIDs
  (`conv_id`/`msg_id` validated, never taken from sender).
- Transport across the shim boundary: Unix domain socket; live delivery is redacted before enqueue.

### 4.2 Identity and authorisation
- UDS peer credentials (`getpeereid`) + per-dispatch, single-use, short-TTL token minted by the
  host at dispatch, bound to `task_id`/`role`/job set, stored outside the repo (mode 0600).
- Authorise per job kind × role, not per participant. Exec grants follow H62 §5 autonomy.

### 4.3 Host lifecycle
- Owner-installed launchd user agent running from the pinned trusted tree; never started by an
  agent. Upgrade by owner only.
- Host resolves `WORKTREE` from a `task_id` against `git worktree list` of the pinned repo;
  rejects paths outside the repo's worktree root and symlinks to Bronze paths.

### 4.4 Closed job registry
- V1: only `sandbox.denial_suite` (args: `commit` only). `code_mode.run` is added only if the H62
  T16 keep/drop gate passes. Unknown kind or any `cmd`/`argv`/`env` field -> `CHANNEL_JOB_DENIED`.
- Each job kind is a capability (`scope: exec`) with version, schema, timeout, receipt,
  idempotency key; reuses `Workshop.Capabilities.Envelope` error codes.

### 4.5 Trusted tree and redaction
- Host executes only from the pinned trusted tree: tree hash matched to the last verify receipt
  and `tests_frozen` hash unchanged; a worktree whose tree differs -> `CHANNEL_UNTRUSTED_TREE`.
- Redact each string leaf before enqueue; redactor error -> `CHANNEL_REDACT_FAILED`, nothing
  persisted or delivered; payload size cap.

### 4.6 Orca-terminal closure
- Hook guard `HG-ORCA-TERMINAL-ESCAPE` denies `orca terminal create/send/split` with a command
  from shimmed agent shells; owner override per session. Implemented in Rust `shell_policy`.

### 4.7 Observability
- `workshop.channel` span (INTERNAL / host): attributes `job_kind`, `status`, `queue_depth`,
  `payload_hash`, `requester_role`, `denial_reason`; events `channel.denied`,
  `channel.backpressure`. Job's `workshop.sandbox`/`workshop.code_mode` span is a child; host
  propagates `TRACEPARENT`.
- Metrics: `channel_denied_count`, `channel_p95_ms` (full H63 §4 records); loss folded into
  `lost_ack_events`.

### 4.8 Limits
- Queue bound 5 open jobs; full -> `CHANNEL_FULL` + event. Per-role concurrency 1; host-level wall
  timeout per job kind; process-group kill (MuonTrap); timeout -> `sandbox.timeout` event,
  receipt `verdict: FAIL`.

## 5. Verification

1. `mix test test/workshop/channel/*_test.exs` (AC-1..AC-3, AC-5..AC-9).
2. `cargo test -p hkit-core shell_policy` (AC-4).
3. Canary secret probe through real `hkit-redact` (AC-7).
4. Owner-started host runs `sandbox.denial_suite` on the pinned tree -> 9/9 `branch=seatbelt`,
   receipt bound to `git_sha` + tree hash (AC-10).
5. `mix workshop.metrics --json` -> `span_completeness=1.0` (AC-11).

## 6. Open questions

Resolved by owner (2026-12-18): scope = broker; host = launchd; S4 = CI macOS; guard override =
per session; store = Elixir event log; retention cites H63 §2.4.

Remaining before implementation:
1. Token store exact path/file mode and owner upgrade procedure.
2. Whether Linux (bubblewrap, no Seatbelt nesting issue) needs the broker at all.
