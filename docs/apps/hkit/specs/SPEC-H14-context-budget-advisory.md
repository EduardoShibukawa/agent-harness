---
type: Spec
id: SPEC-H14
title: Context-Budget Advisory on PostToolUse
description: "When `harness.yaml` sets `context_budget`, the PostToolUse hook reads the session's latest token usage from the host transcript and, once per threshold crossing, adds an advisory line telling the agent to write a handoff and start a new session. It never denies."
rag_index: false
tags: [spec, hooks, context, cost, advisory]
related:
  - docs/specs/SPEC-H08-hooks-gate-deliverables-not-thinking.md
  - docs/adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md
  - crates/hkit-cli/src/hook_state.rs
  - crates/hkit-core/src/loop_guard.rs
updated: 2026-11-27T00:30:00Z
horizon: V1
adrs: [ADR-H05]
status: active
delivery: implemented-unverified
acs:
  AC-1: "`harness.yaml` without `context_budget` parses as before and the feature is off. With `context_budget: {tokens: <int>, warn_at: [<fractions>]}` it parses when `tokens` is in 1000..=10000000 and `warn_at` has 1..=5 entries, each finite and in (0, 1], strictly increasing; any other key, a missing key, a non-finite or out-of-range value, or a non-increasing `warn_at` fails `parse_harness_config`. `schemas/harness_config.schema.json` accepts and rejects the same shapes except ordering, which JSON Schema cannot express (it checks `uniqueItems` only), so `[0.8, 0.6]` is rejected by the parser alone."
  AC-2: "`latest_context_tokens(tail)` returns `input_tokens + cache_read_input_tokens + cache_creation_input_tokens` (missing counters count as 0) of the LAST line of `tail` that parses as JSON with `type` equal to `assistant`, `isSidechain` not `true`, `isApiErrorMessage` not `true`, `message.model` not `<synthetic>`, an object at `message.usage`, and a non-zero total; it skips lines that do not parse (the first line of a tail cut mid-line) and returns `None` when no line qualifies."
  AC-3: "`advise(budget, used, warned)` counts the `warn_at` fractions `f` with `used >= f * tokens` as `level`; it returns `Some((level, text))` only when `level > warned`, where `text` starts with `[hkit] context-budget:` and contains `used`, the percent of `tokens` rounded down, `tokens`, and the instruction to write `.storage/handoff/HANDOFF.md` and continue in a new session; otherwise `None`."
  AC-4: "On PostToolUse for a Claude or Standard host with `context_budget` set and a payload `transcript_path` whose last assistant usage crosses a threshold, the hook output's `additionalContext` contains the advisory line (after any other hint lines); the same call again adds nothing; a compaction (`reset_session`) lets the same level warn again; the decision is `allow` and the exit code 0 in every case, including a missing `transcript_path`, a missing or unreadable file, and a file with no qualifying line; and the transcript file is byte-identical after the hook. When the last assistant line is more than 256 KiB from the end, the advisory still fires (2 MiB retry)."
---

# SPEC-H14 — Context-Budget Advisory on PostToolUse

> **Baseline:** `main` @ `e10f8d9` (SPEC-H13 merged). **Horizon:** V1. **Source:** the alti dogfood token metrics (2026-11-26): the coordinator (Opus 5.5) re-read about 420k cached tokens per turn; cache reads were about 62% of its about US$16.6 (API list price), while three free workers cost about 0. A long coordinator session is the cost driver, and nothing tells the agent when to hand off. **Review (Gemini):** r1 `ctx_6d16e86b678a` FAIL, 2 P0 (citation syntax; schema cannot express ordering), 4 P1 (`Eq` on `HarnessConfig`; synthetic 0-usage assistant lines; tail too short after big tool results; FIFO/seek/lock scope), 3 P2; report `.storage/handoff/spec-h14-review-r1.md`, all applied. The P0s were narrow, so execution started without an r2 (memory `spec-review-loop-cap`).

## 1. Principle

SPEC-H08: hooks gate deliverables, not thinking. Context size is not a deliverable, so the budget only advises, through the PostToolUse `additionalContext` channel the loop guard and hints already use. The agent decides when to hand off; the hook only makes the number visible once per threshold.

## 2. Problem

The agent cannot see its own context size. Claude Code sends `transcript_path` in every hook payload, and each assistant line in that JSONL carries `message.usage`, but hkit ignores both, so the session keeps growing until compaction.

## 3. Target Behavior

### 3.1 Config (`harness.yaml`, off when absent)

```yaml
context_budget:
  tokens: 300000
  warn_at: [0.6, 0.8]
```

`HarnessConfig` gains `#[serde(default)] pub context_budget: Option<ContextBudget>`; `ContextBudget` derives `Debug, Clone, PartialEq, Serialize, Deserialize` (not `Eq`: `f64`), is `#[serde(deny_unknown_fields)]`, and has `tokens: u64` and `warn_at: Vec<f64>`, both required. `HarnessConfig` drops `Eq` from its derive (no caller needs it), and the struct literal in `config.rs`'s inline tests gains `context_budget: None`. `validate_harness_config` calls `context_budget::validate` (AC-1 bounds, `f.is_finite() && f > 0.0 && f <= 1.0`, strictly increasing). The JSON schema gains the same `context_budget` object (`additionalProperties: false`, both keys required, `tokens` integer `1000..=10000000`, `warn_at` `minItems: 1`, `maxItems: 5`, `uniqueItems: true`, items `exclusiveMinimum: 0`, `maximum: 1`).

### 3.2 Pure core (`crates/hkit-core/src/context_budget.rs`, new)

`ContextBudget`, `validate(&ContextBudget) -> Result<(), String>`, `latest_context_tokens(tail: &str) -> Option<u64>` (AC-2) and `advise(budget: &ContextBudget, used: u64, warned: u8) -> Option<(u8, String)>` (AC-3). Sans-IO: strings and numbers in, numbers and text out. Text:

`[hkit] context-budget: ~<used> tokens in context (<pct>% of <tokens>). Write .storage/handoff/HANDOFF.md and continue in a new session.`

### 3.3 Hook wiring (`hkit-cli`)

- `NormalizedHookPayload` gains `transcript_path: Option<String>` (key `transcript_path`).
- `LoopGuardState` gains `#[serde(default)] context_warned: u8`; `reset_session` sets it to 0 (after a compaction the context is smaller, so a later crossing warns again). `ensure_day` does not touch it.
- `loop_guard_state.rs` gains `context_advisory(repo, session, transcript_path, budget) -> Option<String>`: first `fs::metadata(path)` and return `None` unless `is_file()` (opening a FIFO would block until the hook timeout); then open read-only (`File::open`), seek with `SeekFrom::Start(len.saturating_sub(256 KiB))`, read lossily as UTF-8 and call `latest_context_tokens`; if that is `None` and the file is longer than 256 KiB, retry once with a 2 MiB tail (one tool result can exceed 256 KiB). The file is read outside the lock; reading `context_warned`, calling `advise` and storing the new level happen inside one `with_session_store` closure. Any I/O error or `None` from the core returns `None`.
- `run_hook_post_for_session` (`hook_state.rs`) loads the config with `crate::config::load_harness_config(repo)` only when `resolved_sig.is_none()`; when it has `context_budget` and the payload has `transcript_path`, the advisory joins `loop_warnings`/`post_check` in the existing `extra` chain, so it reaches `additionalContext` with kind `loop_guard` and is not recorded as a hint. Accepted side effect: when it is the only extra line, the tool span gets `hkit.loop_warned = "true"` (as `post_check` lines do today); at most `warn_at.len()` times per session, which is noise next to the loop guard's own counts. A config load error yields no advisory (PreToolUse already fails closed on an invalid config).

### 3.4 Bronze

`~/.claude/projects/*` is Bronze (invariant 1). This is a new hkit reader outside the ADR-H05 jail, which covers `hkit-medallion run`: a `sandbox-exec` re-exec on every PostToolUse would not fit the 10 s hook timeout. The read is one `File::open` (no write handle exists), of the path the host itself sent, bounded to 256 KiB, and AC-4 checks that the file is byte-identical. T04 records this as an ADR-H05 consequence line.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-core/src/context_budget.rs` (new, 3.2; its test module is `#[cfg(test)] #[path = "context_budget_tests.rs"] mod context_budget_tests;`, as `bronze.rs` does), `crates/hkit-core/src/context_budget_tests.rs` (new; one table test per AC, each preceded by its own `// SPEC-H14:AC-n` line (the contract parses one AC per `SPEC-` prefix); AC-1 through `parse_harness_config`, including `[0.8, 0.6]`, `.nan` and an unknown key; AC-2 with a synthetic 0-usage line after a real one; `crates/hkit-core/src/lib.rs` denies `unwrap`/`expect`/`panic` in tests too, so use `?` and `assert!`), `crates/hkit-core/src/lib.rs` (`pub mod context_budget;`), `crates/hkit-core/src/config.rs` (field + one `validate` call) | AC-1, AC-2, AC-3 | — | `cargo test -p hkit-core context_budget` and `cargo clippy -p hkit-core --all-targets -- -D warnings` |
| **T02** | `schemas/harness_config.schema.json` (`context_budget`, 3.1), `data-ml/tests/test_contracts.py` (one parameterized test, preceded by `# SPEC-H14:AC-1`, over the same accepted and rejected shapes as T01 minus ordering (`[0.8, 0.6]` is parser-only; test `[0.6, 0.6]` via `uniqueItems` instead), with `Draft202012Validator` as the existing harness-config tests do) | AC-1 | — | `cd data-ml && uv run pytest -q tests/test_contracts.py && uv run ruff format --check tests/test_contracts.py && uv run ruff check tests/test_contracts.py` |
| **T03** | `crates/hkit-core/src/hook_payload.rs` (`transcript_path`), `crates/hkit-core/src/loop_guard.rs` (`context_warned`, `reset_session`), `crates/hkit-cli/src/loop_guard_state.rs` (`context_advisory`), `crates/hkit-cli/src/hook_state.rs` (wiring, 3.3), `crates/hkit-cli/src/hook_state_tests.rs` (already wired from `hook_state.rs`; add one test named `context_budget_advisory_*` preceded by `// SPEC-H14:AC-4`; a temp repo with a `harness.yaml` that sets `context_budget: {tokens: 1000, warn_at: [0.5]}` and a temp transcript; drives `run_hook_post` with a real Claude-shaped payload; covers cross, repeat, compaction reset, missing path, missing file, no qualifying line, the advisory after an existing loop-guard line in the same text, the last assistant line more than 256 KiB from the end (2 MiB retry), and the byte-identical file) | AC-4 | T01 | `cargo test -p hkit-cli context_budget` and `cargo clippy --workspace --all-targets -- -D warnings` |
| **T04** | Coordinator: `docs/tasks/SPEC-H14/*`, this spec (`status: active`, log), `docs/INDEX.md`, `ARCHITECTURE.md` and `CLAUDE.md` (core module list), ADR-H05 consequence line (3.4); rebuild and reinstall `hkit`; only then add `context_budget: {tokens: 300000, warn_at: [0.6, 0.8]}` to this repo's `harness.yaml`; run section 6 | — | T02, T03 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

## 5. Non-Goals

- No deny and no Stop output: Stop stays as it is (SPEC-H08); the advisory reaches the agent mid-turn, where the handoff is written.
- No opencode (`opencode.db` `session_v2`) or Antigravity (`transcript_full.jsonl`) source yet: they send no `transcript_path`, so the hook is a no-op there. A follow-up spec adds them after this one is measured.
- No automatic handoff or new session; no change to compaction.
- No price model: the budget is in tokens.

## 6. Verification (T04)

The reinstalled `hkit` parses this repo's `harness.yaml` with the new block (`hkit doctor --repo .` passes). In a temp repo with `context_budget: {tokens: 1000, warn_at: [0.5]}`, piping a Claude PostToolUse payload whose `transcript_path` points at a copy of a real transcript tail into `hkit hook post --host claude --require-harness-yaml` prints `additionalContext` with the advisory once, and nothing the second time; exit 0 both times.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 | `opencode/hy4-flash-free` |
| 2 | T03 | `opencode/hy4-flash-free` |
| 3 | T04 (coordinator) | — |

Spec review: one Gemini round (r1 `ctx_6d16e86b678a`: FAIL, 2 narrow P0 + 4 P1 + 3 P2, all applied in `2f037b9`; no r2, memory `spec-review-loop-cap`).

Issues found during execution:

- T01 (`ctx_67c291278c2b`, `b71204c`): as specified; `cargo test --workspace` 375 passed (was 372).
- T02 (`ctx_924410f60908`, `f974161`): 14 parameterized schema cases; `[0.8, 0.6]` stays parser-only.
- T03 (`ctx_a2ed30997977`, `89b8b1a`): the loop-guard session key was hoisted out of its `if` so the advisory uses the same key; 376 passed.
- Section 6: the release `hkit` on a copy of a real 256 KiB Claude transcript tail with `tokens: 1000, warn_at: [0.5]` printed the advisory (~169696 tokens) on the first PostToolUse and only the loop-guard line on the second, exit 0 both; the live transcript's hash was unchanged.
