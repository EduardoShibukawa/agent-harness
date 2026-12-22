---
type: Spec
id: SPEC-H34
title: Deterministic Post-Compaction Capsule for OpenCode and CLI Hooks
description: "Deliver a deterministic, bounded (<= 6144 B) post-compaction factual capsule via OpenCode instructions.entry.put (pre-warmed on compaction.started) and synthetic fallback so local models retain exact DOM anchors (#id vs data-testid), JS/TS/Py/Rust symbols, git delta, and verify/last-fail state on the very first post-compaction step without breaking KV prompt caching."
rag_index: false
tags: [spec, compaction, capsule, opencode, symbol-map, dom, loop-prevention]
related:
  - crates/hkit-core/src/intel.rs
  - crates/hkit-cli/src/intel.rs
  - crates/hkit-cli/src/hook.rs
  - crates/hkit-cli/src/hook_state.rs
  - adapters/opencode_plugin.ts
  - adapters/opencode_plugin_v2.test.ts
  - docs/specs/SPEC-H31-symbol-map.md
  - docs/specs/SPEC-H32-symbol-map-filter.md
created: 2026-11-28T17:15:00Z
updated: 2026-11-28T17:21:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`crates/hkit-core/src/intel.rs` gains pure Sans-IO extractors: `extract_dom_contract(path, src)` (distinguishing `#id` vs `testid` across `.html/.htm/.jsx/.tsx/.js/.ts`, normalizing interpolated JS `data-testid` template expressions to `*`, and stripping/ignoring `<svg ...>...</svg>` including single-line inline SVGs), `extract_capsule_symbols(path, src)` (capturing top-level/IIFE `function`/`async function`/`class` at `indent <= 4`, `window.<Name> =`/`globalThis.<Name> =`, `export class`/`export let`, plus existing `extract_public_symbols` for Rust/Python/ESM), and `find_missing_dom_ids(files, anchors)` (when at least one `.html`/`.htm` file is in scope, emitting up to 5 `dom-missing-id` alerts when static `getElementById(\"X\")`/`querySelector(\"#X\")` in JS/TS has no matching `Id` anchor across all extracted `Id` anchors in `.html/.htm/.jsx/.tsx/.js/.ts`, noting when `testid` `\"X\"` exists)."
  AC-2: "`crates/hkit-core/src/intel.rs` gains `PostCompactCapsuleInput` and `format_post_compact_capsule(input, max_bytes)` (default `6144` B). Sections 1–3 enforce strict maximum byte caps (header `<= 280 B`, verify/failure `<= 1400 B` incl. `extract_failure_essential <= 900 B`, git status/diff + `jit_context` `changed_files`/`diagnostics` `<= 900 B` with no duplicated symbols) and roll any unused bytes from Sections 1–3 into Section 4 (`max_bytes.saturating_sub(out.len())`, guaranteeing `>= 3564 B` when `max_bytes >= 6144`) for `dom-missing-id` alerts (`<= 400 B`) and prioritized DOM/symbol entries (`.html/.htm` -> dirty/untracked/jit -> remaining eligible sources, excluding `.css`, truncated on UTF-8 line boundaries)."
  AC-3: "`crates/hkit-cli/src/capsule.rs` (wired via `#[path = \"capsule.rs\"] pub(crate) mod capsule;` inside `crates/hkit-cli/src/intel.rs` without touching `main.rs`, reusing `intel::{load_previous_bundle, map_rel_allowed, read_map_source, rel_path}` and a shared traversal helper to avoid `HG-RATCHET-DUPLICATE-BLOCKS`) builds the capsule under the `3_000ms` post-hook budget: reads `.storage/receipts/latest.json` (skipping `compute_working_tree_hash` when `latest.json` is absent), reads `.storage/receipts/last-fail.log`, collects `git status --short`, `git diff --stat`, and `collect_changed_paths` (dirty + untracked priority), falls back to `harness.yaml` `verify_rules`/`verify_commands` when no receipt exists, and reads prioritized source files (2 MiB cap). `crates/hkit-cli/src/hook_state.rs:112-152` merges the two adjacent `if resolved_sig.is_none()` blocks (`<= 0` net lines) and refreshes `jit_context.json` whenever `!mutated.is_empty() || should_refresh_jit(tool.as_deref())`, passing the first shell-mutated path when `touched` is `None`."
  AC-4: "`crates/hkit-cli/src/hook.rs` delegates `HookPhaseEvent::Compact` in `dispatch_post` to `crate::intel::capsule::dispatch_compact` (reducing `hook.rs` net lines below 735L). Every `HookPhaseEvent::Compact` call executes exactly once per compaction hook invocation: resets the session's `loop_guard` shard, records `HG-POST-COMPACT`, builds the capsule, and emits `{\"hookSpecificOutput\":{\"hookEventName\":\"PostToolUse\",\"additionalContext\":...}}` for `HostKind::Standard`, `{\"hookSpecificOutput\":{\"hookEventName\":\"SessionStart\",\"additionalContext\":...}}` for `HostKind::Claude` `SessionStart`, and `{}` for `HostKind::Agy`, `HostKind::Codex`, and Claude `PostCompact`."
  AC-5: "`adapters/opencode_plugin.ts` adds `session.instructions.entry.{put, remove}` to `OpenCode2Context` and executes at most **one** `hook(\"post\", { event: \"session.compacted\", compaction: true, session_id: sid })` per compaction cycle (preserving `opencode_plugin_v2.test.ts:442`): (a) on `session.compaction.started`, calls `hook(\"post\")` once; if `res.context?.trim()` and `targetSid = sid || rootSessionID`: when `instructions.entry.put` exists, pre-warms `remove` -> `put({ sessionID: targetSid, key: \"hkit-capsule\", value })` and stores the Promise; otherwise buffers `res.context` in memory; (b) on `session.compaction.ended` (or `legacy`/`maybeCompact` fallback outside a 5s per-session dedup cooldown), if `started` already ran in this cycle, awaits the pre-warm Promise or delivers the buffered capsule via `ctx.session.synthetic({ sessionID: targetSid, text, delivery: \"steer\", resume: false, metadata: { source: \"hkit\", rule_id: \"HG-POST-COMPACT\" } })` without calling `hook(\"post\")` again; otherwise calls `hook(\"post\")` once and delivers via `put` or `synthetic(..., { delivery: \"steer\", resume: false })`; (c) on `session.compaction.failed` (`clearOnly`), awaits/clears any in-flight pre-warm before calling `instructions.entry.remove({ sessionID: targetSid, key: \"hkit-capsule\" })`; (d) normal turns never touch `instructions.entry` or `synthetic`, preserving KV prompt caching."
---

# SPEC-H34 — Deterministic Post-Compaction Capsule

> **Baseline:** `agent-harness` `main` @ `60c672f`. **Horizon:** V2.
> **Reviewed baseline evidence:** `/tmp/hkit_kinetix_ink_v2` (131k, OOM @ 73.7k after 16.3k `<think>`) and `/tmp/hkit_kinetix_ink_v3` (65k/8k, stable memory, compacted @ 52.5k → 14.6k, dropped 10/11 → 3/11 after OpenCode prose summary lost DOM `#id` vs `data-testid="new-task"` in `index.html:74` vs `views.js:179`).
> **Carbon r1 review (`ctx_0e07b3d94fb3`, FAIL -> applied here):** removed `compaction_stage` double `hook("post")` (`P0-1`), fixed `red_proof` task/scaffold structure (`P0-2`), fixed `#drawer-copy` JS-created IDs & single-line `<svg>` (`P1-1`), ordered `failed` `remove()` after awaiting pre-warm + `targetSid` guard + top-level TS helper (`P1-2`), merged `hook_state.rs` `if` blocks & shared traversal helper (`P1-3`), rolled unused Section 1–3 bytes into Section 4 (`P2-1`), and used `collect_changed_paths` for untracked file priority (`P2-2`).

## 0. Evidence & Constraints

1. **Why `instructions.entry.put` (pre-warmed on `started`) beats `synthetic` on `ended`:**
   - In `opencode.real` v2.3.2, `SessionRunner.runStep` calls `compact({ reason: "auto" })` and on `status === "completed"` executes `ue = si.create(); continue`, jumping straight to `U(se) -> InstructionState.prepare` (`InstructionEntry` table) before `request.primary(...)` without promoting `SessionInbox`. Thus `synthetic` arrives **1 step late** on `auto`-compact and wakes idle sessions on manual `/compact` (`resume !== false`).
   - Pre-warming `instructions.entry.remove` + `put` (`key: "hkit-capsule"`) during `session.compaction.started` (from the **single** `hook("post")` call per cycle) commits the capsule to SQLite *while* the LLM summarizer runs, so the very first post-compaction step sees `<context key="hkit-capsule">` deterministically, with zero KV cache churn on normal turns.
2. **Why `v3` blinded the model:**
   - `v3/index.html:74` declared `<button class="btn primary" data-testid="new-task">` without `id="new-task"`, while `v3/views.js:179` called `document.getElementById("new-task").addEventListener(...)`; `v3/views.js:101,127` also created and queried `#drawer-copy` dynamically in JS, and `v3/index.html:17` placed `<svg><defs><linearGradient id="lg">...</svg>` on a single line.
   - All 5 JS modules (`store.js`, `board.js`, `views.js`, `metrics.js`, `app.js`) used IIFEs (`window.Kinetix* = (function () { function ... })()`) with 2-space indented functions (`0` `export` keywords, `0` column-0 functions) and dynamic `data-testid` templates.
   - `v3/.storage/receipts/` was empty (no `latest.json`, no `last-fail.log`), and `.storage/jit_context.json` was never created because writes happened via `shell` (`cat > ...`), which `hook_state.rs:140` skipped (`should_refresh_jit("shell") == false`).
3. **Line & complexity budgets (`<= 750L` formatted, `HG-RATCHET-*`):**
   - `crates/hkit-cli/src/main.rs` (`749L`), `hook.rs` (`749L`), `crates/hkit-core/src/config.rs` (`747L`), `hook_state.rs` (`739L`), `crates/hkit-core/src/verify.rs` (`716L`), `crates/hkit-cli/src/hook_state_tests.rs` (`758L`).
   - All new core logic goes into `crates/hkit-core/src/intel.rs` (`405L`, re-exported via `pub use intel::*;` at `lib.rs:37`). All new CLI logic goes into `crates/hkit-cli/src/capsule.rs`, declared as `#[path = "capsule.rs"] pub(crate) mod capsule;` inside `crates/hkit-cli/src/intel.rs` (`648L`), keeping `main.rs` and `hook_state_tests.rs` untouched and reducing `hook.rs` below `735L`.

## 1. Target Behavior

### 1.1 Pure Extractors & Capsule Formatter (AC-1, AC-2; T01)
- In `crates/hkit-core/src/intel.rs`:
  - `DomAnchorKind { Id, TestId }` and `DomAnchor { path: String, line: u32, kind: DomAnchorKind, name: String }`.
  - `extract_dom_contract(path: &str, src: &str) -> Vec<DomAnchor>`:
    - Scans `.html`, `.htm`, `.jsx`, `.tsx`, `.js`, `.ts`.
    - Strips `<svg`..`</svg>` spans (both single-line inline `<svg ...>...</svg>` and multi-line SVG blocks) before scanning `id=` so SVG `<defs>`/`linearGradient` IDs never pollute DOM anchors.
    - Extracts `id="X"` / `id='X'` (`Id`) and `data-testid="X"` / ``data-testid=`X` `` (`TestId`, normalizing `${...}` template spans to `*` and `"prefix-" + expr` to `prefix-*`).
  - `extract_capsule_symbols(path: &str, src: &str) -> Vec<SymbolSignature>`:
    - For `.rs`/`.py`: delegates to `crate::verify::extract_public_symbols`.
    - For `.js`/`.jsx`/`.ts`/`.tsx`: captures `export [default] [async] function|class|interface|type|const|let`, top-level `window.<Name> =` / `globalThis.<Name> =` (`indent == 0`), and `function` / `async function` / `class` with `indent <= 4` (excluding control keywords `if|for|while|switch|catch|return`).
  - `find_missing_dom_ids(files: &[(String, String)], anchors: &[DomAnchor]) -> Vec<String>`:
    - Runs when at least one `.html`/`.htm` file is in `files` / `anchors`.
    - Scans `.js`/`.jsx`/`.ts`/`.tsx` lines for static `getElementById("X")` / `getElementById('X')` / `querySelector("#X")` / `querySelector('#X')` (alphanumeric/`_`/`-` identifiers).
    - Checks against **all** extracted `Id` anchors across `.html/.htm/.jsx/.tsx/.js/.ts` (so JS-created DOM IDs like `#drawer-copy` in `views.js:101` do not false-positive).
    - Emits up to 5 alerts when `X` has no `Id` anchor: `WARN dom-missing-id <path>:<line> -> #<X> (<note>)`, noting `only data-testid="<X>" exists` when a matching `TestId` anchor exists.
  - `format_post_compact_capsule(input: &PostCompactCapsuleInput, max_bytes: usize) -> String`:
    - Default `max_bytes = 6144`.
    - Sections 1–3 enforce strict maximum byte caps (for `max_bytes >= 6144`: Section 1 `<= 280 B`, Section 2 `<= 1400 B`, Section 3 `<= 900 B`; proportional for smaller `max_bytes`), and **Section 4 receives all remaining budget** `max_bytes.saturating_sub(out.len())` (guaranteeing `>= 3564 B` when `max_bytes >= 6144`, and up to `~5500 B` when `latest.json`/git diff are absent), truncating strictly on UTF-8 `\n` line boundaries:
      1. **Header (`<= 280 B`):** `[hkit] POST-COMPACT CAPSULE (ground truth; overrides prose summary)` + targeted `read` (`offset`/`limit`) anti-loop directive.
      2. **Verify State (`<= 1400 B`):** latest receipt `verdict`, `summary`, `[STALE]` flag if `tree_stale`, `extract_failure_essential(last_fail_log, 900)`, and exact re-verify command (`receipt.command` or `harness.yaml` fallback commands, noting `hkit verify --repo .` when `stacks` is empty).
      3. **Git & JIT Delta (`<= 900 B`):** `git status --short` (excluding `.storage/`), `git diff --stat`, plus `jit_context` `changed_files` and `diagnostics` (no duplicate symbol listing).
      4. **DOM & Symbol Map (remainder):** `dom-missing-id` alerts (`<= 400 B`), followed by file lines ``- `<path>` (<lines>): [ids: #a:L #b:L] [testids: t:L] [syms: fn:L]`` ordered by priority (`.html/.htm` → dirty/untracked/jit → remaining eligible sources; size desc; path asc).

### 1.2 CLI Capsule Collector, Shell JIT & Multi-Host `dispatch_compact` (AC-3, AC-4; T02)
- `crates/hkit-cli/src/capsule.rs` (wired as `#[path = "capsule.rs"] pub(crate) mod capsule;` in `crates/hkit-cli/src/intel.rs`):
  - Reuses `super::{load_previous_bundle, map_rel_allowed, read_map_source, rel_path}` and parametrizes a shared candidate traversal helper in `intel.rs` (zero copy-paste of `collect_map_candidates` to stay clean under `HG-RATCHET-DUPLICATE-BLOCKS`). Excludes `.css`.
  - Uses `crate::collect_changed_paths(repo)` so dirty **and untracked** files (`??`) both receive top priority after `.html/.htm`.
  - Fast path when `.storage/receipts/latest.json` is absent: **never** spawns `compute_working_tree_hash` (saves 4 `git` subprocesses); reads `harness.yaml` `verify_rules`/`verify_commands` for suggested verify commands.
  - When `latest.json` exists: computes `tree_stale` via `compute_working_tree_hash` and reads `.storage/receipts/last-fail.log` when `verdict != "PASS"` or `tests_failed > 0`.
  - Reads prioritized repo files up to `MAX_CAPSULE_FILES = 16` (`2 MiB` read cap per file).
  - `dispatch_compact(root, host, hk, payload, norm) -> u8`:
    - Always calls `loop_guard::reset_session` on the session shard, records `HG-POST-COMPACT`, builds the capsule once, and prints host-valid JSON:
      - `HostKind::Standard` → `{"hookSpecificOutput":{"hookEventName":"PostToolUse","additionalContext": capsule}}`
      - `HostKind::Claude` when `hook_event_name == "SessionStart"` → `{"hookSpecificOutput":{"hookEventName":"SessionStart","additionalContext": capsule}}`
      - `HostKind::Agy`, `HostKind::Codex`, and Claude `PostCompact` → `{}`
- `crates/hkit-cli/src/hook_state.rs:112-152`:
  - Merge the two adjacent `if resolved_sig.is_none()` blocks (`<= 0` net lines so `hook_state.rs <= 740L`) and trigger `refresh_jit_delta` when `!mutated.is_empty() || should_refresh_jit(tool.as_deref())`, passing `mutated.first().map(String::as_str)` when `touched` is `None`.
- `crates/hkit-cli/src/hook.rs:430-455`:
  - Replace inline `Compact` block with `return crate::intel::capsule::dispatch_compact(&root, host, hk, payload, norm.as_ref());`.

### 1.3 OpenCode Adapter Pre-Warm & Fallback (AC-5; T03)
- `adapters/opencode_plugin.ts`:
  - Extend `OpenCode2Context["session"]` with optional `instructions?: { entry?: { put?: (input: { sessionID: string; key: string; value: unknown }) => Promise<unknown>; remove?: (input: { sessionID: string; key: string }) => Promise<unknown> } }`.
  - Extract a **top-level** helper (outside `createPluginRuntime` so `createPluginRuntime` stays compact under `max_function_lines` / `max_nesting_depth`) managing `prewarmedBySess`, `pendingCapsuleBySess`, `compactedInCycle`, and `lastCompactedAtBySess` (5s dedup cooldown across `ended`, `legacy`, and `maybeCompact`):
    - **`"started"`** (when `!activeCompactions.has(key)`): marks `activeCompactions.add(key)` and `compactedInCycle.add(key)`; invokes **`hook("post", { event: "session.compacted", compaction: true, session_id: sid })` exactly once**; if `res.context?.trim()` and `targetSid = sid || rootSessionID`:
      - If `instructions.entry.put` exists: stores an async pre-warm Promise (`remove({ sessionID: targetSid, key: "hkit-capsule" })` then `put({ sessionID: targetSid, key: "hkit-capsule", value: res.context })`, best-effort) in `prewarmedBySess`.
      - Else: stores `res.context` in `pendingCapsuleBySess` (never calls `synthetic` during `"started"`).
    - **`"ended"`**: removes `activeCompactions`, sets `compactedPending` + `lastCompactedAtBySess`; resolves `targetSid = sid || rootSessionID`.
      - If `compactedInCycle.delete(key)` is true: does **not** call `hook("post")` again; awaits any `prewarmedBySess` entry (and deletes it) or delivers buffered `pendingCapsuleBySess` via `ctx.session?.synthetic?.({ sessionID: targetSid, text, delivery: "steer", resume: false, metadata: { source: "hkit", rule_id: "HG-POST-COMPACT" } })`.
      - Else (no preceding `"started"`): calls `hook("post")` once and delivers via `put` or fallback `synthetic(..., { delivery: "steer", resume: false })`.
    - **`"failed"` (`clearOnly: true`)**: deletes `activeCompactions`, `compactedPending`, `compactedInCycle`, `pendingCapsuleBySess`; **awaits** any in-flight `prewarmedBySess.get(key)` (best-effort) before calling `instructions.entry.remove({ sessionID: targetSid, key: "hkit-capsule" })`.
    - **`"legacy"` / `maybeCompact`**: skipped if within 5s dedup cooldown of `lastCompactedAtBySess`; otherwise executes the `"ended"` single-hook delivery path.

## 2. Leaf Tasks
| ID | Repo | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|---|
| **T01** | agent-harness | `crates/hkit-core/src/intel.rs`, `crates/hkit-cli/src/intel_tests.rs` | AC-1, AC-2 | — | `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q` |
| **T02** | agent-harness | `crates/hkit-cli/src/capsule.rs`, `crates/hkit-cli/src/intel.rs`, `crates/hkit-cli/src/hook.rs`, `crates/hkit-cli/src/hook_state.rs`, `crates/hkit-cli/src/hook_tests.rs` | AC-3, AC-4 | T01 | same as T01 + `hkit verify --layer contract` |
| **T03** | agent-harness | `adapters/opencode_plugin.ts`, `adapters/opencode_plugin_v2.test.ts` | AC-5 | — | `bun test adapters/opencode_plugin_v2.test.ts` |

- **Worker model:** `opencode/hy4-flash-free` (`hye4`).
- **Waves:** T01 + T03 in Wave 1 (disjoint Rust core vs TS adapter); T02 in Wave 2 after T01 merges.
- **RED / Citations discipline (`contract.rs:216-347`):**
  - Cite every AC individually as `// SPEC-H34:AC-n` (never `AC-1, AC-2`).
  - **T01:** `intel_tests.rs` is already compiled, so follow the 3-commit sequence: (1) `scaffold(SPEC-H34 T01): stub capsule types and pure signatures` in `crates/hkit-core/src/intel.rs` returning empty values + `hkit verify --diff`; (2) `test(SPEC-H34 T01): RED` touching only `crates/hkit-cli/src/intel_tests.rs` (compiles and fails on `assert!`); (3) `feat(SPEC-H34 T01): implement capsule extractors and formatter` touching only `crates/hkit-core/src/intel.rs`.
  - **T02:** `hook_tests.rs` is already compiled (`631L`), so `test(SPEC-H34 T02): RED` drives existing `dispatch_post` / `run_hook_post_for_session` directly without any scaffold commit, then GREEN adds `capsule.rs` + wiring.
  - **T03:** `test(SPEC-H34 T03): RED` in `adapters/opencode_plugin_v2.test.ts` fails on `expect(...)` (`bun test`), then GREEN updates `adapters/opencode_plugin.ts`.

## 3. Non-Goals
- No `compact_at` or proactive `ctx.session.compact` in `context_budget.rs` (deferred to SPEC-H35; local models use `limit: { context: 65536, output: 8192 }`).
- No edits to `crates/hkit-cli/src/main.rs` (`749L`), `crates/hkit-core/src/config.rs` (`747L`), `crates/hkit-core/src/verify.rs` (`716L`), or `crates/hkit-cli/src/hook_state_tests.rs` (`758L`).
- No CSS class, `name`, or `aria-label` extraction, and no LLM summarization inside the capsule.
- No global adapter install (`mise run install`) or PR/push without owner confirmation.

## 4. Verification
1. `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`
2. `bun test adapters/`
3. `hkit verify --diff --ratchet --layer all` and `hkit verify --layer contract`
4. Live smoke with `opencode --standalone` on a local Kinetix fixture confirming `<context key="hkit-capsule">` is present on the very first step after auto-compaction.
