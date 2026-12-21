# SPEC-H67 review — Agent Communication Channel (2026-12-18)

Reviewer: Claude Opus 5.5 (Orca worker, task `task_232674045b88`, read-only).
Subject: `docs/specs/SPEC-H67-agent-communication-channel.md` (draft, 104 lines). The draft is
not committed. It exists only as an untracked file in the `basslet` worktree, and this review
read it there. The other inputs are SPEC-H62/H63/H65/H66 (identical on `basslet` and this
branch), `.storage/handoff/HANDOFF.md` §6–§8 and "V1 progress (2026-12-18)", and
`docs/reports/2026-12-18-v1-plan-review.md`. The review also used the real code it touches:
`adapters/agent_shim.ts`, `projects/orchestrator/lib/workshop/sandbox/*` and
`projects/orchestrator/priv/sandbox/macos.sb`.

## Verdict: **accept-with-fixes (shrink first)**

The goal is right. Agents should not need an unshimmed Orca terminal to get sandbox or
code-mode work done. As written, though, §4.6 moves the escape hatch to another process
instead of closing it. An unsandboxed host runs whatever the message asks for, on code the
requesting agent can edit. The general bidirectional bus and external-agent membership are
also V2-sized and duplicate Orca's own mail. Accept the spec only after the P0 fixes below,
and narrow the V1 scope to a **closed-vocabulary execution broker**. That is a small, owner-run
host that accepts a fixed set of job kinds and returns receipts. General agent chat and
external participants move to V2.

## Answers to the review questions

1. **Does it solve shim nesting without a new escape hatch?** It solves nesting: the host is
   not under the Bronze shim, so it can call `sandbox-exec` (exit 71 is avoided). It does not
   avoid a new escape hatch. Three gaps:
   - (a) The payload vocabulary is open (`kind`/`payload` are free-form).
   - (b) The flagship job, "run the real-branch denial suite", is `mix test` in the agent's
     worktree. The BEAM test process is not sandboxed; only the runner child is
     (`runner_client.ex`, `macos.sb`). An agent edits `denial_test.exs` or a `mix.exs` alias,
     then asks the host to run it, and that is arbitrary code outside Bronze.
   - (c) Nothing closes the existing route. Any shimmed agent can still run
     `orca terminal create/send`, and the spec even names "Orca terminal" as a valid host
     launcher.
   See F1, F2 and F3.
2. **Are Bronze, redaction and fail-closed preserved?** Partly.
   - Redaction runs before persistence, but there is no rule for live delivery, which is also
     an export (F6).
   - Fail-closed covers authentication and backpressure, but not an unavailable redactor or an
     unknown job kind.
   - The Bronze claim in AC-2 ("guards still apply to all participants") cannot be enforced
     for a process outside the shim. The channel can only promise that it grants nothing
     beyond the requester's own scope (F4, F5).
3. **Is the scope realistic for V1?** No. Ack, ordering, durability, an in-memory pub/sub,
   external membership, authentication, backpressure and a new metric family add up to a
   message broker. V1 needs only "agent asks, the trusted host runs one of N fixed jobs, a
   receipt comes back". Shrink it (F8).
4. **Does it conflict with existing specs?** Yes, in five places:
   - SPEC-H62 §4: a second durable store, beside the single-writer SQLite event log (F9).
   - SPEC-H62 §6: a parallel request path that skips the capability API and its scoped
     exec grants (F10).
   - SPEC-H63 §2.2/§2.3/§4: the span and metric definitions are incomplete and could carry
     content (F11).
   - SPEC-H65 §2.1: the risk floor does not cover the new trust boundary (F12).
   - Horizon: H62 is V2, while H67 claims V1 and replaces H62-T17 (F13).
5. **Milestone impact:** S4 decouples from H67 (do a CI or owner-run receipt now). A new S9,
   the minimal broker, comes after S5 and absorbs H62-T17. H62-T16 and S2 then depend on S9.
   S7 gains one risk-floor row. S6 gains an optional macOS CI denial job. S1 does not change.
   See §4.
6. **Missing ACs and open questions:** see §3. Before implementation, settle the job
   vocabulary, the host launcher and owner, the identity model, the commit-pinning rule, the
   Orca-terminal closure, the redaction-failure behaviour and the store choice.
7. **Can an external agent bypass Bronze through the channel?** Yes, in four ways:
   - The shared secret sits in `.storage/`, which every shimmed agent can read (F4).
   - The worktree path can be supplied by the requester and becomes the profile's
     `WORKTREE` read allowlist (F5).
   - Job code can be edited by the agent (F2).
   - `conv_id` is used in a file path without a stated sanitisation rule (F7).
   An external process can always read Bronze with its own file access. The channel cannot
   prevent that, so the spec must not claim it does. What the channel must guarantee is that
   it never becomes a way to read Bronze or run unsandboxed code for a shimmed agent.

## 1. Findings

Severity scale. **P0** blocks acceptance. **P1** must be fixed before implementation starts.
**P2** should be fixed in the spec, but implementation can proceed.

| ID | Sev | Section | Issue | Suggested fix |
|---|---|---|---|---|
| F1 | P0 | §4.6, AC-4 | Open job vocabulary. "Sandbox and code-mode runs are triggered via channel messages, executed by a host … NOT under the shim." No rule limits what a message can ask the host to run, so a free-form `kind`/`payload` is a remote shell outside Bronze. This is the same escape as the Orca terminal, with a nicer API. | Replace with a **closed job registry** (data, owner-reviewed, protected path): e.g. `sandbox.denial_suite` (no args except `commit`) and `code_mode.run` (`script` as data, capability set, task worktree id). Unknown kind → `CHANNEL_JOB_DENIED`, recorded, never run. No argv/command/env fields in any job schema. |
| F2 | P0 | §4.6, §5.4 | Agent-controlled code runs unsandboxed. `sandbox.denial_suite` = `mix test test/workshop/sandbox/denial_test.exs`. The test BEAM and the `Workshop.Sandbox.Host` run outside any profile. Only the runner child is under `macos.sb`. If the host runs this from the requester's worktree, the agent controls the code (tests, `mix.exs`, `config/*.exs`, deps). The same holds for code mode: the host *process* must be trusted code, and only the *script* may be untrusted data. | The host executes only from a **pinned trusted tree**: the main checkout at a ref on `main`/`basslet`, clean tree, `blake3` tree hash matched to the last `hkit verify` receipt, and `tests_frozen` hash unchanged. A request from a worktree whose tree differs is denied. Code mode reads the task worktree as data through `WORKTREE`, read-only, but host and runner code come from the pinned tree. Add an AC with a negative test: an edited `denial_test.exs` in a worktree → denied. |
| F3 | P0 | §1, §4.6, Goals 4 | The old route stays open. The spec says it "removes the need" for the Orca terminal and lists "Orca terminal" as a host launcher. Need is not the problem; *ability* is. Any shimmed agent can still `orca terminal create --command …` (HANDOFF §7–§8). If the host can be started from an Orca terminal by an agent, the agent controls the host too. | (a) The host is **owner-started only**: a launchd user agent installed by the owner, or `mise run channel-host` run by the owner. Never started by an agent. (b) Add a hook guard (Rust `shell_policy`, a new `HG-ORCA-TERMINAL-ESCAPE`) that denies `orca terminal create/send/split` with a command from shimmed agent shells, with an owner override. (c) An AC proves the denial. Without (b), E2 is not resolved. |
| F4 | P0 | §4.2, OQ-1, AC-6 | The shared secret is readable by the agents it is meant to keep out. A "shared secret from `.storage/` (owner-provisioned)" sits in the repo's `.storage/`, which every worker can read (the agent shim limits Bronze paths, not `.storage/`). Any shimmed agent can authenticate as "external". Authentication by holding a secret does not separate trust domains here. | Identity comes from the **transport and dispatcher**, not from a secret. Use a Unix domain socket with peer credentials (`getpeereid`), plus a per-dispatch, single-use, short-TTL token. The host mints the token at dispatch, it is bound to `task_id`/`role`/job set, and it is stored outside the repo (e.g. `~/Library/Application Support/hkit/`, mode 0600, not on the Bronze allowlist). Authorise per job kind × role, not per participant. Resolve OQ-1 this way before implementation. |
| F5 | P0 | §4.6, AC-2, §5.2 | The requester can choose the read allowlist. `macos.sb` allows `file-read*` under `(param "WORKTREE")` and `(param "APP_ROOT")`. If a job carries a worktree path, a request with `WORKTREE=$HOME` (or `~/.claude/projects`) makes Bronze readable inside the sandbox. AC-2's "Bronze guard blocks a forbidden read" tests the wrong layer: an external process can read files without the channel at all. | The host resolves `WORKTREE` from a **task id** against `git worktree list` of the pinned repo. Reject any path that is not a registered worktree, that is under `$HOME` but outside the repo's worktree root, or that resolves through a symlink to a Bronze path (reuse `bronze_names`/`bronze_jail` path checks via `hkit` CLI). Restate AC-2 as: "the channel grants no read/exec beyond the requester's task scope; a job naming a Bronze or out-of-tree path is denied and recorded". |
| F6 | P1 | §4.4, AC-3 | Redaction gaps. (a) Live delivery through the in-memory pub/sub can reach an external participant before or without redaction, and delivery to an external participant *is* export. (b) Redactor unavailable (the `hkit-redact` Port fails) is not specified, so a raw write is possible. (c) `redact_text` over a structured payload can break JSON or miss keys. | Redact **before enqueue**, so every recipient and the log see only redacted bytes. Redactor error → `CHANNEL_REDACT_FAILED`, message rejected, nothing persisted (fail-closed, like H62 T2). Redact each string leaf, and reject payloads over a size cap. The canary AC covers the log, live delivery and trace export. |
| F7 | P1 | §4.1 | Path built from message input. `.storage/orchestrator/channel/<conv>/messages.jsonl` uses `conv_id` as a directory name. There is no rule against `../`, absolute paths or symlinks. | `conv_id` is host-minted (ULID), validated `^[0-9A-Z]{26}$`, never taken from the sender. Better still, use the SQLite store (F9) and drop per-conversation files. |
| F8 | P1 | §2, §4.1–4.3 | Scope is V2-sized. General bidirectional comms, external membership, in-memory pub/sub, ordering and durability make a broker. Orca already provides coordinator↔worker mail (`orca orchestration`). The owner asked for V1 grounded in the running MVP with no gold-plating (HANDOFF 2026-12-18). | V1 = **execution broker**: request → job (closed registry) → receipt/result → reply, one request per job, idempotency key, at-least-once with dedupe. Agent↔agent chat and external membership → V2 non-goal (reuse Orca mail meanwhile). Keep "external" only for the owner-run host itself. |
| F9 | P1 | §4.1, §4.3 vs H62 §4 | Second durable store. An append-only JSONL beside H62's single-writer SQLite WAL event log (`state.db`) duplicates durability, replay and the redaction path, and risks two sources of truth. | Channel requests and replies are **events in the existing event log** (kinds `channel.request/accepted/denied/result`), using the same writer, redaction and replay. No JSONL. This also answers OQ-2: the code lives in the Elixir workshop, not in Rust. |
| F10 | P1 | §4.6 vs H62 §6, AC-5 | It skips the capability API. H62 §6 requires that "the host validates every capability request" and that "write/execute capabilities are separate scoped grants with approval rules". The channel adds a parallel request path with its own authorisation. | Each job kind is a **capability** (`scope: exec`) with a version, schema, timeout, receipt and idempotency key, reusing `Workshop.Capabilities.Envelope` error codes (`SANDBOX_DENIED`, etc.). The channel is only the transport across the shim boundary. Exec grants follow H62 §5 autonomy: high-risk jobs need recorded approval. |
| F11 | P1 | §4.5, AC-5 vs H63 §2.2–2.3, §4 | Span and metrics definitions are incomplete. `workshop.channel` has no attribute allowlist, so a payload or argv could end up in a span, which H63 §2.3 forbids. `channel_lost_messages`, `channel_p95_ms` and `channel_queue_depth` lack the H63 §4 metric record (`numerator`, `denominator`, `coverage_rule`, `definition_version`), and "lost messages" duplicates `lost_ack_events`. "trace_id when available" ignores the one-trace-per-attempt rule. | Add a row to H63 §2.2 (via an H63 task): `workshop.channel` INTERNAL / host, attributes `workshop.channel.job_kind`, `.status`, `.queue_depth`, `.payload_hash`, `.requester_role`, `.denial_reason`; events `channel.denied`, `channel.backpressure`. The job's `workshop.sandbox`/`workshop.code_mode` span is a child, and the host propagates `TRACEPARENT`. Fold loss into `lost_ack_events`. Add `channel_denied_count` and `channel_p95_ms` with full metric records. |
| F12 | P1 | — vs H65 §2.1 | The new trust boundary is not in the risk floor. Changes to the job registry, host, authorisation or the new hook guard are guardrail changes, but the deterministic floor would classify them as medium slice code. | H65 §2.1 critical row gains: job registry file, `lib/workshop/channel/**` host and authorisation, launchd plist/`mise` task, and `HG-ORCA-TERMINAL-ESCAPE`. Make it an S7 task (H65-T03 neighbour) so `hkit risk` enforces it. |
| F13 | P2 | frontmatter | Horizon, ADR and related-task gaps. `horizon: V1` while the runtime spec it extends (H62) is `V2`. There is no `adrs:` key, although this changes a trust boundary (ADR-H08 runtime, plus the E2 owner decision). It does not say it supersedes H62-T17 or resolves E2/E3. | Add `adrs: [ADR-H08]` and a short decision record for E2 (the owner chose a broker over the Orca terminal). State "supersedes H62-T17; resolves E2, E3 on acceptance". Keep `status: draft`. |
| F14 | P2 | AC-1..AC-6 | ACs violate the H66 §2 one-observable-outcome rule. AC-1 has five outcomes, AC-4 two, AC-6 three. None has `kind`/`recipe`/`oracle`. | Split them as in §3 below, each with a bounded recipe (H66 §3.3 `sandbox` row style) and an executed-test receipt. |
| F15 | P2 | §5.4 | The S4 proof is tied to H67 needlessly. T11 is already 9/9 `branch=seatbelt` at `1723ca6a` (v1-plan-review §5). The missing piece is a reproducible receipt (H62-T15). Since the repo became public (E1), GitHub-hosted macOS runners are not under the hkit shim and can run the denial suite at the PR's SHA. | Decouple: H62-T15 runs in CI (`macos-latest` job running `mix test test/workshop/sandbox/denial_test.exs`, with the receipt as an artifact), or the owner runs it once. H67 §5.4 then re-proves it through the broker as a regression, not as the first proof. |
| F16 | P2 | §4.3, AC-6 | Backpressure, retention and replay details are missing. There is no queue bound value, no sender-visible error, no retention, and no replay semantics (exactly-once vs at-least-once). OQ-3 is left open. | Bound 5 open jobs (mirrors the H62 escalation queue). A full queue → `CHANNEL_FULL` to the sender, plus an event. Results are at-least-once, deduped by `msg_id`/idempotency key. Retention follows H63 §2.4 (event log long-term, artifacts 30 days); resolve OQ-3 by citation. |
| F17 | P2 | §4.6 | No resource or concurrency limits on the host. One host runs requests from many agents. Without a per-requester cap, one worker can starve the proof jobs. There is also no wall timeout for `sandbox.denial_suite` as a whole. | Per-role concurrency 1; host-level wall timeout per job kind; process-group kill (reuse MuonTrap); timeout → `sandbox.timeout` event and receipt `verdict: FAIL`. |

## 2. Security summary (Q7)

The trust boundary after the fixes:

```
shimmed agent ──(UDS + per-dispatch token)──▶ owner-started host (pinned trusted tree)
   │ job = {kind ∈ registry, task_id, commit, script-as-data}        │
   │                                                                  ├─ resolve worktree from task_id (no paths in)
   ✗ orca terminal create/send (HG-ORCA-TERMINAL-ESCAPE)              ├─ run Sandbox.Host → runner under macos.sb
                                                                      └─ redact → event log → receipt → reply
```

Bypass paths found in the draft, each closed by a fix above:
1. Free-form job → unsandboxed command (F1).
2. Agent-edited test or mix code run by the unsandboxed host (F2).
3. Agent starts its own host or keeps using the Orca terminal (F3).
4. The `.storage/` secret is readable by shimmed agents (F4).
5. A requester-chosen `WORKTREE`/`APP_ROOT` widens the Seatbelt read allowlist to Bronze (F5).
6. `conv_id` path traversal into `.storage/` or outside it (F7).
7. Raw payload delivered live before redaction (F6).

Residual risk the spec should state plainly: a truly external process (not shimmed) is
outside Bronze by definition. The channel neither adds nor removes its access. Bronze
read-only for such processes is an owner/OS concern, not a channel property.

## 3. Missing ACs (proposed replacement set, one outcome each)

| AC | kind | Statement | Recipe → oracle |
|---|---|---|---|
| AC-1 | sandbox | A request with an unknown `kind` (or with `cmd`/`argv`/`env` fields) is denied with `CHANNEL_JOB_DENIED` and nothing executes | `mix test test/workshop/channel/registry_test.exs` → denial event present; no runner spawned (`orphan_process_count=0`) |
| AC-2 | sandbox | `sandbox.denial_suite` from a worktree whose tree hash ≠ the pinned trusted tree is denied | same suite; fixture worktree with an edited `denial_test.exs` → `CHANNEL_UNTRUSTED_TREE` |
| AC-3 | sandbox | A job whose resolved worktree is not a registered worktree of the repo (or resolves to a Bronze path) is denied | fixture: symlinked dir → `~/.claude/projects` → deny + event |
| AC-4 | cli | A shimmed agent shell running `orca terminal create --command …` is denied by `HG-ORCA-TERMINAL-ESCAPE` | `cargo test -p hkit-core shell_policy` → exit 2 + hint |
| AC-5 | sandbox | A request without a valid per-dispatch token, or a replayed one, is denied; the token cannot be read from the repo tree | test + `rg` over `.storage/` finds no token |
| AC-6 | trace | Redactor failure rejects the message; nothing is persisted or delivered | fault-injected `hkit-redact` → `CHANNEL_REDACT_FAILED`, log unchanged |
| AC-7 | trace | Canary secret in a payload is absent from the event log, live reply and OTLP export | real `hkit-redact` canary (HANDOFF §5 probe 3) |
| AC-8 | sandbox | Acknowledged requests survive host kill/restart and complete once (dedupe by idempotency key) | kill -9 during the job → `lost_ack_events=0`, exactly one receipt |
| AC-9 | sandbox | Queue full → `CHANNEL_FULL` returned to the sender; no silent drop | fill to bound+1 |
| AC-10 | sandbox | The real-branch denial suite run through the broker on the pinned tree yields 9/9 `branch=seatbelt` and a receipt bound to `git_sha` + tree hash | owner-started host; receipt `verdict: PASS`, `tests_run=9` |
| AC-11 | trace | `workshop.channel` spans carry only H63 §2.3 allowlisted attributes and parent the job's sandbox span | `mix workshop.metrics --json` → `span_completeness=1.0`; allowlist assertion |

Open questions to resolve before implementation (replace OQ-1..3):
1. Host launcher and lifecycle: a launchd user agent or an owner-run `mise` task? Who upgrades
   it, and how does it pin the trusted tree? This is an owner decision and replaces E2/E3.
2. Initial job registry: only `sandbox.denial_suite` and `code_mode.run`? Code mode depends on
   the H62 T6 keep/drop gate. If H62-T16 measures tokens > 0.70×, code mode is dropped and
   `code_mode.run` is never added.
3. Where the token store lives and its file mode; whether Linux (bubblewrap, no Seatbelt
   nesting issue) needs the broker at all.
4. Owner override for `HG-ORCA-TERMINAL-ESCAPE`: per session, or verifier role only?
5. Retention: cite H63 §2.4 (resolves draft OQ-3).
6. Language: Elixir workshop, in the event log, as one writer (resolves draft OQ-2). A "Rust core"
   host would break the Sans-IO core invariant (AGENTS.md map), and the only Rust change needed
   is the hook guard in `shell_policy`.

## 4. Milestone impact and recommended slice order

Current validated order (v1-plan-review §5): S4 → S8 → S5 → S7 → S3 → S1 → S6 → S2.

| Slice | Change |
|---|---|
| S4 (H62-T15) | **Decoupled from H67.** The real-branch receipt comes from a CI macOS job, or from one owner run in a plain terminal, now. No agent uses the Orca terminal for it. It is still first. |
| S9 (new, H67-min) | Execution broker per §3 (AC-1..AC-11): host, registry, token, event-log integration and spans. Absorbs **H62-T17** (code-mode host outside shim). Split into ≤ ~70-call tasks: T01 registry + event kinds + denial tests; T02 token/UDS identity; T03 trusted-tree pinning + worktree resolution; T04 spans/metrics (H63 rows); T05 owner launcher + AC-10 run. Needs S8 (fail-closed DoD gate) and S5 (span plumbing). |
| S7 (H65) | Add the F12 risk-floor rows, and the `HG-ORCA-TERMINAL-ESCAPE` guard as a Rust task (it is `critical` because it touches guardrails). The guard can land before S9: it closes E2's escape even if the broker slips. |
| S1 (H59) | No change. |
| S6 (H64) | Optional C-task: the macOS CI denial-suite job from S4 becomes a required check once E1 enforcement is on. No dependency on H67. |
| S2 (H60) | Now depends on S9 indirectly: H62-T16 (eval baseline, code-mode tokens) needs `code_mode.run` through the broker. Without S9, S2 runs on single-call evidence only. |

**Recommended order:** S4 (CI/owner receipt) → S8 → S5 → S7 (+ escape guard, risk rows) →
**S9 (H67-min)** → H62-T16 → S3 (parallel, docs-only) → S1 → S6 → S2.

S9 goes after S7, so that the guard and the risk floor apply to the broker's own PRs. It goes
before H62-T16 and S2 because those need code-mode runs outside the shim.

## 5. What the spec author should change (checklist)

- [ ] §2 Goals and §3 Non-Goals: V1 = execution broker. Agent chat and external membership →
      V2 non-goal (F8).
- [ ] §4.1 → event-log events, no JSONL, host-minted IDs (F7, F9).
- [ ] §4.2 → UDS peer credentials + per-dispatch token outside the repo; authorise per job ×
      role (F4).
- [ ] §4.4 → redact before enqueue; fail-closed on redactor error; redact each string leaf (F6).
- [ ] §4.5 → H63 span row + metric records (F11).
- [ ] §4.6 → closed registry, pinned trusted tree, worktree from task id, owner-started host,
      Orca-terminal guard (F1–F3, F5, F10, F17).
- [ ] ACs → §3 set; frontmatter `adrs`, supersedes H62-T17, resolves E2/E3 (F13, F14).
- [ ] §5.4 → regression re-proof; first proof via CI or owner (F15).
- [ ] Keep `status: draft`.
