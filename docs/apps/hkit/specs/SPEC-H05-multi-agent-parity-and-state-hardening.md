---
type: Spec
id: SPEC-H05
title: Multi-Agent Parity, Sharded Locked State & Rust Tool Spans
description: Architectural specification and leaf-task DAG for achieving full hook, loop-guard, compaction, stop-gate, and OTLP parity across OpenCode, Claude Code, Antigravity, Pi, Codex, and DSH, with file-locked per-session JSON state and slop-budget compliance.
rag_index: false
tags: [spec, multi-agent, hooks, loop-guard, otlp, state-store, claude, codex, pi, antigravity, opencode]
related:
  - docs/INDEX.md
  - docs/reports/2026-11-25-hkit-loop-guard-and-gate-hardening.md
  - harness.yaml
  - crates/hkit-core/src/hooks.rs
  - crates/hkit-core/src/loop_guard.rs
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-cli/src/config.rs
updated: 2026-11-25T18:45:00Z
delivery: draft
---

# SPEC-H05 — Multi-Agent Parity, Sharded Locked State & Rust Tool Spans

> **Baseline:** `main` @ `f2dc391` (post-[2026-11-25 report](file:///Users/shibuka/orca/agent-harness/docs/reports/2026-11-25-hkit-loop-guard-and-gate-hardening.md))  
> **Audited by:** Claude Opus 5.5 (`ctx_c159fd477f3f`, `ctx_a6d41d628087`)  
> **Target Worker Profile:** `opencode` / `cent-ai/hy4-flash-free` (leaf tasks scoped to 1–5 files and <= 48k active context to guarantee 0 compactions).

---

## 1. Problem & Audit Summary

OpenCode v2 reached 4/4 PASS on `alti` (`dogfood-r5`), but the remaining 5 runtimes (`Claude Code`, `Antigravity`, `Pi`, `Codex`, `DeepSeek Harness`) suffer from enforcement blind spots, missing compaction resets, broken/passive stop gates, and missing OTLP telemetry. Additionally, the Opus 5.5 audit identified 7 blocking architectural issues:

1. **Duplicate execution across scopes (`attach` vs `install-user`):** Repo-local `.opencode/plugins/hkit.ts` and `.pi/extensions/hkit.ts` load *alongside* user-level plugins without a load-once guard (`globalThis.__hkitLoaded`), double-firing hooks and burning stop retries in 1 turn. Same risk applies to `.claude/settings.local.json` vs `~/.claude/settings.json` (`--require-harness-yaml` difference breaks Claude command-string dedup), and `run_attach` currently overwrites `.claude/settings.local.json`.
2. **Claude `PostToolUseFailure` missing:** Claude fires `PostToolUse` only on success; failures go to `PostToolUseFailure`. Without it, `hkit`'s 3x circuit breaker never observes Claude tool failures.
3. **Codex positional trust hash (`codex-cli 0.171.0`):** `~/.codex/config.toml` keys hook trust by `[hooks.state.".../hooks.json:<event>:<group>:<idx>"]` + `trusted_hash`. Prepending invalidates Orca's `:0:0` trust; newly appended hooks stay silently inactive (or block TUI) until trusted by a human; changing command strings breaks the hash.
4. **Codex strict output schema (`additionalProperties: false`):** Binary inspection of `codex.real` confirms `pre-tool-use.command.output`, `post-tool-use.command.output`, `post-compact.command.output`, and `stop.command.output` reject unknown top-level keys (`rule_id`, `exit_code`, `hkit`).
5. **DSH hooks bridge absent:** `@deepseek-ai/dsh-hooks-claude-code` is only a `devDependency` of `@deepseek-ai/dsh@0.2.2-rc.5` and is not installed on disk (`dsh` PATH shim works; `adapters/dsh_wrapper.py` is obsolete).
6. **Pi 1.6.0 lifecycle:** `agent_end` is not final; `agent_before_settle` (`{ entries: [...], continue: true }`) is the real continuation boundary (confirmed in `runPrintMode` + `AgentSession._runBeforeSettleBoundary`), and `agent_settled` is final for `tracer.finish()`.
7. **Concurrency & scaling races on `.storage/*.json`:** `loop_guard.json` already grew to ~40 KB (4 unpruned sessions in one map), and `hook_state.json`/`stop_gate.json`/`hint_warnings.json` use unguarded `fs::write`. Parallel Claude `Read`/`Grep` hooks cause torn writes (`HG-HOOK-CORRUPT-STATE`) and lost updates.

---

## 2. Target Architecture & Non-Negotiable Invariants

### 2.1 Single-Source Rust Ownership (Thin Adapters)
- **No bundler / no shared TS runtime directory (`Q1`):** `opencode_plugin.ts` and `pi_extension.ts` remain single self-contained files embedded via `include_str!`.
- **Rust owns payload normalization (`S2`):** `crates/hkit-core/src/hook_payload.rs` normalizes all host shapes (`Claude`, `Codex`, `Agy`, `Standard`/OpenCode/Pi) into `NormalizedHookPayload` + `HostKind` (`ClaudeLike` | `Agy`).
- **Rust owns `tool.call` spans (`S2b`):** `hkit hook pre` creates `.storage/spans/open/<call_id>.json` (`OpenOptions::create_new`); `hkit hook post` (and `pre` deny) closes it and appends to `HKIT_OTEL_JSONL`; `hkit hook stop` sweeps stale orphans (`hkit.orphan=true`). OpenCode & Pi delete their TS `tool.call` span + `readModeForTool` shell-regex code.
- **OpenCode / Pi `agent.task` & `llm.call` resume fix:** TS tracers use delta span export (`exportedCount`) and reopen `agent.task.endTimeUnixNano` on new activity after an idle pause; `hkit-core/src/correlate.rs` applies *last-wins-by-spanId* deduplication so updated root spans are not ignored.

### 2.2 Sharded, File-Locked JSON State Store (No SQLite in Hook Path)
- **CLI module (`crates/hkit-cli/src/state_store.rs`):**
  - `with_locked_json::<T>(path, f)`: acquires exclusive `std::fs::File::lock()` (stable since Rust 1.89; workspace uses `rustc 1.100`) on a **sidecar `<file>.lock`** (never the data file, since atomic rename swaps the inode), reads `T::default()` if missing, applies `f(&mut state)`, writes `<file>.tmp.<pid>` in the same directory, and atomically `fs::rename`s.
  - **Per-session shards:** `.storage/state/sessions/<blake3(session_id)[..16]>/{loop_guard,stop_gate,breaker,hints}.json`. Solves `R5` shared-worktree breaker interference and unbounded `loop_guard.json` growth.
  - **GC & legacy migration:** `gc(repo, 7 days)` runs on `hkit hook stop` / `hkit doctor`. First run splits legacy `.storage/loop_guard.json` into shards and renames it to `.migrated`.
  - **External contracts remain files:** `trace.otlp.json`, `hook_events.jsonl` (`O_APPEND`), `.storage/receipts/latest.json` (tmp+rename).

### 2.3 Security, Output Contracts & Slop Budget
- **Secret allowlist (`R2`):** `payload_preview` records only `{ tool_name, path, redacted_cmd, session_id, event }` (never raw `output`/`stdout`/`result`/`tool_response`/`content`).
- **Stop-gate bounds (`R4`):** Retain 2-retry cap per `(session_id, tree_hash)` **plus** secondary consecutive cap (`<= 5`) when `stop_hook_active == true`.
  - `Claude`: deny = `exit 2` + stderr; `HG-STOP-UNSATISFIED` = `exit 0` + `{"systemMessage": "..."}`.
  - `Codex`: strictly honor `additionalProperties: false` on every hook output JSON (`{}`, `{"decision":"block","reason":...}`, `{"continue":true,"systemMessage":...}`).
  - `Agy`: always `exit 0`; honor `fullyIdle == false` and `terminationReason == "MAX_FORCED_INVOCATIONS"` before gating; route through `evaluate_stop_with_cap` keyed by `conversationId`.
- **Slop budget (`harness.yaml`):** All production and test files under `crates/` and `adapters/` remain `<= 750L` (target `<= 500L` for modified/split files). `harness.yaml` `verify_rules` uses `bun test adapters/` so split test files are never skipped.
- **Global `--require-harness-yaml` (`R9`):** Every globally installed hook command MUST include `--require-harness-yaml` so non-`hkit` repos fail open.

---

## 3. Leaf-Task Execution DAG (`opencode` / `cent-ai/hy4-flash-free`)

Every task below is sized for a single fresh Orca leaf context window (`<= 5` files, explicit file/line anchors, and self-contained verification).

```mermaid
flowchart TD
  T00["T00: Onda 0 Probes + Fixtures"] --> T01["T01: S1 Hook & Core Split"]
  T00 --> T02["T02: S1 Config -> user_adapters Split"]
  T00 --> T03["T03: S1 TS Tests Split + harness.yaml"]
  T01 --> T04["T04: S2 state_store.rs + Sharding"]
  T02 --> T04
  T04 --> T05["T05: S2 hook_payload.rs Normalizer"]
  T05 --> T06["T06: S2 Wire Normalizer, Caps & Allowlist"]
  T06 --> T07["T07: S2b Rust tool_spans.rs + correlate.rs"]
  T07 --> T08["T08: S3 OpenCode Delta & Shrink"]
  T07 --> T09["T09: S3 Pi BeforeSettle & Shrink"]
  T06 --> T10["T10: S3 Claude & AGY Templates"]
  T08 --> T11["T11: S4 Dedup Policy & install-user Sync"]
  T09 --> T11
  T10 --> T11
  T11 --> T12["T12: S5 Codex Hooks & Retire dsh_wrapper"]
```

### Task Catalog

| ID | Slice | Scope (Disjoint Files) | Deps | Acceptance Check |
|---|---|---|---|---|
| **T00** | `Onda 0` | Capture remaining runtime probes (Codex `exec_command`/`apply_patch` payloads + untrusted `codex exec` + `exit 2`, Claude dedup/parallel, Orca foreign-hook preservation, AGY `.agents` vs global precedence) into `tests/fixtures/hooks/<host>/*.json` | — | Fixtures committed/saved + `T05` schema verified |
| **T01** | `S1` | Deduplicate `HookEvent` (`fn record`), extract `crates/hkit-cli/src/hook_tests.rs` from `hook.rs` (`745L`), split `crates/hkit-core/src/hooks.rs` (`740L`) -> `+shell_policy.rs` | `T00` | `cargo test --workspace`; both files `<= 550L` |
| **T02** | `S1` | Extract `crates/hkit-cli/src/user_adapters.rs` from `config.rs` (`748L`) with install/uninstall/doctor/JSON merge helpers + tests | `T00` | `cargo test -p hkit-cli`; `config.rs <= 450L` |
| **T03** | `S1` | Split `adapters/opencode_plugin.test.ts` (`746L`) -> `+opencode_plugin_v2.test.ts`; switch `harness.yaml` `verify_rules` to `bun test adapters/` | `T00` | `bun test adapters/` all pass; each file `<= 450L` |
| **T04** | `S2` | Implement `crates/hkit-cli/src/state_store.rs` (`File::lock` sidecar + `tmp/rename` + per-session shards + 7d GC + legacy `loop_guard.json` migration); migrate `hook_state.rs`, `loop_guard_state.rs`, `hints.rs`, `hints_tests.rs` | `T01, T02` | `cargo test -p hkit-cli` (incl. parallel lock stress test) |
| **T05** | `S2` | Create `crates/hkit-core/src/hook_payload.rs` (`HostKind`, `NormalizedHookPayload`, `HookPhaseEvent::Compaction`, aliases `exec_command`/`apply_patch`/`NotebookEdit`/`ask_question`/AGY search keys/`conversationId`, `PostCompact`/`SessionStart(compact)`/`session_compact`) + fixture tests | `T04` | `cargo test -p hkit-core` against `tests/fixtures/hooks/**` |
| **T06** | `S2` | Wire `NormalizedHookPayload` into `hook.rs`, `hook_state.rs`, `loop_guard_state.rs`, `hints.rs`, `verify_rules.rs`; session-scoped breaker (`R5`), `stop_hook_active` cap (`<= 5`), `HG-STOP-UNSATISFIED` `systemMessage`, strict Codex JSON output, AGY `fullyIdle`/`MAX_FORCED_INVOCATIONS`, allowlist `payload_preview` | `T05` | `cargo test --workspace` + `cargo clippy --workspace --all-targets -- -D warnings` |
| **T07** | `S2b` | Implement `crates/hkit-cli/src/tool_spans.rs` (`.storage/spans/open/<call_id>.json` via `create_new`, close/append `tool.call` to `HKIT_OTEL_JSONL`, `blake3(conversationId)` AGY trace seed, stop orphan sweep) + *last-wins* in `crates/hkit-core/src/correlate.rs` | `T06` | `cargo test --workspace` (span lifecycle + duplicate-span correlation tests) |
| **T08** | `S3` | Update `adapters/opencode_plugin.ts`: `globalThis.__hkitLoaded` guard, delta export (`exportedCount` + reopen root end time), delete TS `tool.call` spans & shell `readModeForTool` regex; add resume test in `opencode_plugin_stop.test.ts` | `T07, T03` | `bun test adapters/opencode_plugin*.test.ts` |
| **T09** | `S3` | Update `adapters/pi_extension.ts` & `pi_extension.test.ts`: `globalThis.__hkitLoaded`, `agent_before_settle` (`continue: true`) + `agent_settled` (`tracer.finish()`), `session_compact`, `ctx.sessionManager.getSessionId()`, root `"agent.task"`, `llm.call`, timeouts on `pre`/`stop`, surface post denies, drop TS tool-span code | `T07, T03` | `bun test adapters/pi_extension.test.ts` |
| **T10** | `S3` | Update `adapters/claude_settings.json` (enumerated `Bash\|Edit\|Write\|MultiEdit\|NotebookEdit\|Read\|Grep\|Glob` on Pre/Post/`PostToolUseFailure`, separate `AskUserQuestion` Pre, `PostCompact`, `SessionStart(compact)`, `--require-harness-yaml`) + `adapters/antigravity_hooks.json` (`SessionStart` seed) + `hints_tests.rs` | `T06` | `cargo test -p hkit-cli hints_tests` |
| **T11** | `S4` | Implement dedup policy (`attach` skips host adapters when `install-user` active; non-destructive merge on `.claude/settings.local.json`), idempotent atomic `tmp+rename` + `*.hkit.bak` merge/uninstall in `user_adapters.rs` for Claude/AGY/OpenCode/Pi, + `doctor` drift/dup/shim integrity checks | `T08, T09, T10` | `cargo test -p hkit-cli user_adapters` + temp `$HOME` install/uninstall/doctor tests |
| **T12** | `S5` | Add `adapters/codex_hooks.json` (append-only after Orca, frozen commands with `--host codex --require-harness-yaml`), wire into `user_adapters.rs` + `doctor` trust check, retire `adapters/dsh_wrapper.py` + `run.rs::launch_dsh_with_otel`, update `CLAUDE.md` module list | `T11` | `mise run test-all` + `hkit verify --diff --ratchet --layer all` |

---

## 4. Orca Leaf-Window Dispatch Contract (`cent-ai/hy4-flash-free`)

When dispatching any slice `T01`–`T12` in Orca:
- **Worker placement:** `--environment local --agent opencode --model cent-ai/hy4-flash-free` (`--worktree new-child --name hkit-<id>` for parallel slices; `--worktree current` only for strictly sequential single-owner waves).
- **Mandatory worker preamble:**
  1. Edit **only** files listed in the task's `Scope` table (fail closed if another file seems needed — use `orca orchestration ask`).
  2. Never run full `mise run test-all` on intermediate slices if only Rust/TS changed; run the task's exact `Acceptance Check` + `hkit verify --diff --ratchet` before `worker_done`.
  3. Keep every touched file `<= 550L` (`slop_budget` max `750L`).

## 5. Onda 0 Probe Results

Read-only/isolated probes (`/tmp/onda0-*`) captured real hook/runtime evidence. Canonical fixtures
now live under `tests/fixtures/hooks/<host>/` (5 per host: `pre_shell`, `pre_edit`, `post_failure`,
`post_compact`, `stop`) for the T05 normalizer tests. Codex live `exec` was network-blocked
(`codex_api::endpoint::responses_websocket: failed to connect`), so Codex fixtures are
schema-exact payloads authored from the embedded draft-07 schemas; all other hosts are grounded
in extracted binary/runtime evidence.

### 5.1 Codex (0.171.0)
- Event vocabulary is `PreToolUse` / `PostToolUse` / `PostCompact` / `Stop` — **no `PostToolUseFailure`
  event exists** (grep count 0 across the binary). Failure is conveyed via `tool_response.is_error`,
  not a distinct event.
- `PreToolUse.input` requires `cwd,hook_event_name,model,permission_mode,session_id,tool_input,
  tool_name,tool_use_id,transcript_path,turn_id`; `tool_input`/`tool_response` are unconstrained
  (`true`). `permission_mode` enum: `default|acceptEdits|plan|dontAsk|bypassPermissions`.
- `PostCompact.input` requires `cwd,hook_event_name,model,session_id,transcript_path,trigger,turn_id`
  — **no `permission_mode`**; `trigger` enum `manual|auto`.
- `Stop.input` requires `last_assistant_message` (nullable) and `stop_hook_active` (bool), plus
  `cwd,hook_event_name,model,permission_mode,session_id,transcript_path,turn_id`.
- Output schemas are `additionalProperties: false`: only `continue,decision,hookSpecificOutput,
  reason,stopReason,suppressOutput,systemMessage` are accepted. `decision` enum `approve|block`;
  `hookSpecificOutput.hookEventName` is required, with `permissionDecision` (`allow|deny|ask`)
  and `updatedInput`. Unknown keys such as `rule_id`/`exit_code`/`hkit` are rejected — normalizer
  output must not leak them into Codex strict envelopes.
- Source: `strings ~/.local/bin/codex.real > /tmp/onda0-codex-strings.txt`; schemas at
  `/tmp/onda0-codex-strings.txt` (`pre-tool-use.command.input`, `post-tool-use.command.input`,
  `post-compact.command.input`, `stop.command.input`) and `/tmp/onda0-codex-schema-region.txt`.

### 5.2 Claude (2.1.327)
- Event table includes `PreToolUse`, `PostToolUse`, `PostToolUseFailure` (distinct from
  `PostToolUse`), `PreCompact`, `PostCompact`, `Stop`, `UserPromptSubmit`, `SessionStart`.
- `--hook-concurrency` is bounded to `[1,100]`. No built-in dedup of concurrent hooks was found;
  idempotency remains hkit's responsibility.
- Common payload keys: `tool_name`, `tool_input` (`command` for Bash, `file_path` for Edit),
  `tool_use_id`, `session_id`, `hook_event_name`, `stop_hook_active`, `last_assistant_message`.
  Compact fixtures use `PostCompact` with `source`/`trigger`; examples use
  `echo '{"tool_name":"Bash","tool_input":{"command":"ls"}}' | <cmd>` for Pre/Post and
  `echo '{}' | <cmd>` for Stop/UserPromptSubmit/SessionStart.
- Source: `strings ~/.local/bin/claude.real > /tmp/onda0-claude-strings.txt`;
  `claude.real --version` → `2.1.327`.

### 5.3 Antigravity (agy 1.5.14)
- Global `~/.gemini/config/hooks.json` has a top-level **`hkit`** entry (PreToolUse/PostToolUse/Stop,
  `hkit hook ... --host antigravity --require-harness-yaml`, timeout 10, `type:"command"`) coexisting
  with foreign **`orca-status`** keys (PreInvocation/PostInvocation/PreToolUse/PostToolUse/Stop)
  dispatched via `/bin/sh` wrappers calling `~/.orca/agent-hooks/antigravity-hook.sh`. The repo-local
  `.agents/hooks.json` contains only `hkit`. This confirms foreign-hook preservation and
  same-event-name coexistence are required — hkit must not overwrite or drop foreign keys.
- Hooks always `exit 0`. Stop emits `{"decision":""}`, PostToolUse emits `{}`, PreToolUse emits
  empty output. Input vocabulary (counted from binary strings): `conversationId` (187),
  `sessionId` (132), `tool_name` (81), `toolName` (48), `terminationReason` (11), `fullyIdle` (10),
  `MAX_FORCED_INVOCATIONS` (2). Touched-path keys exercised by the normalizer: `Path`,
  `TargetFile`, `AbsolutePath`, `SearchPath`, `SearchDirectory`, `DirectoryPath`, `Query`,
  `Pattern`, `StartLine`, `EndLine`, `CommandLine`.
- Source: `strings /opt/homebrew/bin/agy`; `~/.gemini/config/hooks.json`;
  `~/.orca/agent-hooks/antigravity-hook.sh`. `config.toml` trust keys are positional
  (`:event:group:idx` + `trusted_hash`), so hook lists are **append-only** — prepending a hook
  invalidates Orca's existing `:0:0` trust.

### 5.4 Pi (pi-coding-agent 1.6.0)
- Lifecycle types (`.../pi-coding-agent/dist/core/extensions/types.d.ts`):
  `agent_before_settle` extends `BoundaryState` `{entries,continue,context,outcome}` and returns
  `BoundaryResult {entries?,continue?}`; `agent_settled {aborted}`; `session_compact`
  `{compactionEntry,fromExtension,reason:"manual"|"threshold"|"overflow",willRetry}`. Session id
  comes from `ctx.sessionManager.getSessionId()`.
- Adapter (`adapters/pi_extension.ts`) constructs `pre` payloads as
  `{ tool_name: ev.toolName, tool_input: ev.input ?? {} }` and `post` payloads adding
  `tool_response`, `is_error`, `content`, and optional `session_id`/`sessionId`. Fixtures exercise
  both alias families (`session_id|sessionId`, `toolCall.id|callID|toolCallId`) plus compaction via
  `session_compact`/`session.compacted`/`source:"compact"`.
- Source: `~/.pi/agent/install/releases/1.6.0/node_modules/@earendil-works/pi-coding-agent/dist/
  core/extensions/types.d.ts`; `adapters/pi_extension.ts`.

### 5.5 Normalizer contract exercised by fixtures
Fixtures jointly cover all T05 alias/normalization rules: session id
(`session_id|sessionId|conversationId`), tool-use id (`tool_use_id|toolCall.id|callID|toolCallId`),
shell aliases (`exec_command`/`run_command`/`shell`/`bash`/`sh`/`zsh`), `NotebookEdit`,
`ask_question`/`ask_user_question`/`AskUserQuestion`/`question`, AGY touched-path keys, and
compaction signals (`compaction:true`/`session.compacted`/`PostCompact`/`SessionStart(source=compact)`/
`session_compact`). Every fixture passes `python3 -m json.tool`.

