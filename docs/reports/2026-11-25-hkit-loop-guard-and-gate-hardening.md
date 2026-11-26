# Report: `hkit` Loop-Guard, Compaction Telemetry, Gate Hardening & `r5` Calibration (2026-11-25)

**Repository:** `/Users/shibuka/orca/agent-harness` (`main` @ `744cc47`)  
**Scope:** End-to-end hardening of `hkit` execution harness, OpenCode v2 plugin telemetry/enforcement, cross-stack verification gates, and 5-round dogfood validation (`cal` -> `r2` -> `r3` -> `r4` -> `r5`) on `alti`.

---

## 1. Executive Summary

Over 16 commits on 2026-11-25 (`c16f9af`..`744cc47`), `agent-harness` moved from fragile heuristic compaction/loop-guard enforcement and passive OpenCode stop hooks to a **fail-closed, cross-stack verified, OTLP-observable execution harness** validated to **4/4 (100%) PASS** on the full `alti` dogfood benchmark (`dogfood-r5-*`):

- **Zero wasted compaction storms & shell bypasses:** Switched worker pool/self-improvement routing (`harness.yaml` @ `744cc47`) to `opencode/hy4-flash-free` (removing `cent-ai`'s `65,536`-token artificial limit) and fixed OpenCode v2.3.2 `session.compaction.*` event subscription + loop-guard windowing. Compactions dropped from **14/8/5/10** per run (`cal`) and **41–55** per round (`r3`–`r4`) to **0 across all 4 `r5` runs**.
- **82.3% / 72.4% active-token reduction on identical tasks:** `dogfood-r5-aging` completed in **151,535 active tokens** (`71` LLM calls, `85` tools, `863.7s` OTLP wall time) vs **857,539 active tokens** (`264` LLM calls, `2423.4s`) in `cal` and **549,184 active tokens** (`156` LLM calls, `1302.8s`) in `r4`.
- **100% live gate effectiveness (`r4` & `r5`):** `experimental.idle` (`ctx.session.synthetic`), `PreToolUse` receipt gates on `worker_done` (`HG-DONE-NO-RECEIPT`) and `git commit` (`HG-COMMIT-*`), plus cross-stack `verify_rules` caught missed verification live in production (`r4-aging`, `r4-payouts`, `r5-aging`, `r5-invoices`, `r5-approvals`), forcing clean `hkit verify --diff` receipts before worker completion.
- **Zero false `HG-LOOP-READ-3X` blocks on source/test code** in `r3`, `r4`, and `r5` (only legitimate blocks on repeated `.reports/*` log reads: `2` in `r3`, `1` in `r4`, `1` in `r5-approvals`).

---

## 2. Chronology of Changes (`2026-11-25`)

All commits landed on `main` in `/Users/shibuka/orca/agent-harness`:

| Phase | Commits (`H:M:S`) | Core Engineering Delivered |
|---|---|---|
| **1. Tree-sitter Intel & Baseline Ratchet** | `c16f9af` (`00:08`), `6b78f86` (`00:49`), `85a34a8` (`01:23`), `01694d0` (`01:36`), `8adfb3e` (`02:59`), `6579761` (`02:59`), `dde39ca` (`02:59`) | Retired legacy `--lsp` probe & LSP JSON-RPC codec (`-467` LOC); added tree-sitter AST queries (`crates/hkit-cli/queries/{js,python,rust,ts}.scm`, `ast.rs`) and append-only `PostToolUse` hints (`hints.rs`); added 37-field `RunMetrics`, OpenCode v2 export parser, and 3-arm `alti_efficiency_baseline.json` (`no_harness` `160,777` active -> `current_ratchet` `129,414` active, `-19.5%`). |
| **2. Loop-Guard & Compaction Precision** | `cacf8ed` (`06:42`), `b16c1d5` (`08:04`), `78c42b2` (`08:26`), `e477b6c` (`09:53`), `7ae5c7c` (`10:53`), `14955dd` (`12:09`), `cfeee99` (`12:53`) | Added `read`/`search` loop guard (`HG-LOOP-READ-3X`), partner hint paths, and `hkit.loop_warned` OTLP attribute. Following Opus 5.5 telemetry audit (`ctx_e9ca59789e30`), wired real OpenCode v2.3.2 `session.compaction.{started,ended,delta,failed}` hooks, added AST-based shell read tracking (`loop_guard_shell.rs`), blocked headless `question` prompts, decayed post-compaction counts with a 2-block relief cap, deduplicated compaction events, and excluded grep/single-read alternation false positives. |
| **3. Gate & Cross-Stack Hardening** | `b516cec` (`14:51`) | Based on Opus 5.5 gate audit on `r3` (`ctx_477fbb9d8209`), implemented P0/P1 hardening across 11 files (`+1247/-240`) via 3 parallel `cent-ai/hy4-flash-free` workers (`hkit-s1-opencode`, `hkit-s2-gates`, `hkit-s3-verify`): synchronous `experimental.idle` continuation, `worker_done` + `git commit` receipt gates, `git -c core.hooksPath` bypass guard, dirty-tree stop eligibility + 2-retry cap (`HG-STOP-UNSATISFIED`), and schema-backed `verify_rules` / consultative `post_checks`. |
| **4. Config & Provider Calibration** | `744cc47` (`16:54`) | Calibrated `/Users/shibuka/orca/agent-harness/harness.yaml`: scoped `verify_rules` and `post_checks` for `adapters/**`, `harness/**`, and `data-ml/**`; switched `prefer_providers`, `pool_models`, and `self_improvement.model` to `opencode/hy4-flash-free` with `cent-ai` in `fallback_chain`. |

---

## 3. Deep Technical Audits & Design Fixes

### 3.1 Loop-Guard & Compaction Audit (Opus 5.5, `ctx_e9ca59789e30` on `cal`)
Replaying `cal` OTLP traces revealed why workers entered shell bypass cascades (`88` shell reads in `cal-aging`, `60`+ in `cal-invoices`):
1. `cent-ai/hy4-flash-free` enforced `limit.context=65536 / output=8192` in `~/.config/opencode/opencode.json`, triggering frequent real compactions at ~48k context (`14x` aging, `10x` approvals, `8x` invoices, `5x` payouts in `trace.otlp.json`).
2. `opencode_plugin.ts` only listened for legacy `session.compacted` / `compaction`, missing OpenCode v2.3.2 `session.compaction.*` events completely. Fallback heuristics missed 5 compactions in `aging` and fired 1 LLM step late — right after post-compaction re-reads had already been denied (`HG-LOOP-READ-3X`).
3. Blocking shell reads before fixing compaction detection would have trapped workers with zero recovery path. Fixes in `14955dd` and `cfeee99` resolved explicit compaction tracking (**41/41 exact** in `r3`, **55/55 exact** in `r4`) and eliminated false denies (`0` on code/tests in `r3`–`r5`).

### 3.2 Stop Gate, Git Hooks & Coverage Audit (Opus 5.5, `ctx_477fbb9d8209` on `r3`)
Investigating why `r3-aging` (`overview.js:19` leaking `CON-001`) and `r3-payouts` (`payouts.js:41` TypeError when `settlement_summary` is omitted) escaped despite passing workers exposed two compounding gaps:
1. **Passive Stop Hook:** OpenCode v2 `handleV2Event("session.idle")` ran `hook("stop", {})` after execution completed and discarded the `HookResult` — `HG-STOP-NO-RECEIPT` was logged in `r3`, never enforced. Meanwhile, workers reported readiness via `orca orchestration send --type worker_done --outcome succeeded` before going idle.
2. **Cross-Stack Extension Blind Spot:** `filter_stacks_for_diff` selected `typescript` for `.js` edits, running `web/tsconfig.json` (which excludes `src/copilot/ui/js/**`), missing Python-hosted Node DOM tests (`tests/integration/test_ui_plain_language.py`, 3s, 9 tests). Also, `check_git_segment` skipped `-c <val>` with `i += 2`, leaving `git -c core.hooksPath=/dev/null commit` unguarded.

### 3.3 Hardening Implemented (`b516cec`)
- **OpenCode Synchronous Stop Continuation (`adapters/opencode_plugin.ts`, 733L):** Registers `ctx.session.hook("experimental.idle")` when present, guards against `background === true` and child subagents, calls `hkit hook stop`, and injects `ctx.session.synthetic` (`<hkit> HG-STOP-...: Run hkit verify --diff...`). Tags exhausted stops with `hkit.stop_unsatisfied="true"`. Verified by `adapters/opencode_plugin_stop.test.ts` (5 tests; full `bun test`: `26 pass, 0 fail`).
- **PreToolUse Receipt & Git Bypass Gates (`crates/hkit-core/src/hooks.rs`, 740L; `hook.rs`, 745L; `hook_state.rs`, 554L):** Enforces `evaluate_stop_gate` on `git commit` (`HG-COMMIT-*`) and `orca orchestration send --type worker_done --outcome succeeded` (`HG-DONE-NO-RECEIPT`); blocks `git -c core.hooksPath=...` (`commit|push|merge`) and `git config core.hooksPath` (`HG-NO-VERIFY-BYPASS`); gates `stop` on dirty trees (`HG-STOP-CLEAN-TREE`) with a 2-retry cap per `(session_id, working_tree_hash)` in `.storage/stop_gate.json` and `stop_hook_active` awareness.
- **Cross-Stack `verify_rules` & Debounced `post_checks` (`verify.rs`, 739L; `verify_rules.rs`, ~430L; `config.rs`; `schemas/harness_config.schema.json`):** Segment-glob matching maps changed files (e.g. `src/copilot/ui/**` -> `tests/integration/test_ui_plain_language.py` & `tests/ui/test_ui_js.py`, `web/**` -> `scripts/export_ui_contract.py --check`) onto `verify --diff` regardless of extension. `PostToolUse` runs `post_checks` with `blake3` debounce (`.storage/post_check_cache.json`), 5s timeout, and `<= 600` char feedback.

---

## 4. Dogfood Progression on `alti` (`cal` -> `r5`)

Four complex full-stack tasks (`aging_summary`, `invoice_summary`, `settlement_summary`, `approvals_summary`) across backend Python, Pydantic/Zod contracts + UI fixtures, Legacy JS views, and React views:

| Round | Commit / Model | `alti` Suite Pass | Compactions (Hook / Real) | False `READ-3X` (Code/Test) | Notable Gate & Telemetry Observations |
|---|---|---|---|---|---|
| **`cal`** | `7ae5c7c` / `cent-ai/hy4-flash-free` | **4/4** (manual retry on `approvals`) | `0` / (`14, 10, 8, 5`) | Multiple -> shell bypass | `aging`: `857,539` active, `264` LLM, `2423.4s`, `88` shell reads, `7` denies. |
| **`r2`** | `14955dd` / `cent-ai/hy4-flash-free` | **3/4** (`payouts` failed `biome check`) | Tracked (`5=5, 7=7, 11v6, 21v16`) | `5` on `invoices` (`grep`/`read` alt.) | Prompted `cfeee99` exclusion of grep/single-read alternation + compaction dedup. |
| **`r3`** | `cfeee99` / `cent-ai/hy4-flash-free` | **2/4** (`aging` & `payouts` failed `test_ui_plain_language.py`) | **41 == 41** (`11, 8, 14, 8`) | **0** (`2` on `.reports/`) | `HG-STOP-NO-RECEIPT` logged but dropped passively by OpenCode v2 -> triggered Opus gate audit. |
| **`r4`** | `b516cec` / `cent-ai` -> `opencode` fallback | **4/4** (`aging` `1688`, `payouts` `1690`, `invoices` `1691`, `approvals` `1690` pass, `web-check ok`) | **55 == 55** (`9, 7, 23, 16`) | **0** (`1` on `tsc.log`) | **Live rescues:** `r4-aging` (`HG-STOP-NO-RECEIPT` via `experimental.idle`) & `r4-payouts` (`HG-DONE-NO-RECEIPT`). `aging` active `-13%` (`549,184`), `payouts` `-15.7%` (`451,258`). `cent-ai` outage >30m forced provider switch. |
| **`r5`** | `744cc47` / `opencode/hy4-flash-free` | **4/4** (all suites + `export_ui_contract --check` + `web-check`) | **0 == 0** across all 4 runs | **0** (`1` legit on `web/.reports/check.json`) | **3/4 live `HG-DONE-NO-RECEIPT` rescues** (`aging`, `invoices`, `approvals`); `payouts` verified proactively (`270/270`, `ratchet=PASS`). `post_check_cache` active on all 4 runs. |

### 4.1 Round `r5` Detailed Metrics (Verified on Clean Detached Worktrees from `6954810`)

| Worktree (`alti` task) | Git Diff (`+/-`) | Receipt (`hkit verify --diff`) | LLM Calls (OTLP / Export) | Tools (OTLP / Export) | Active Tokens (In / Out / Reas) | Cache Read (Export) | OTLP Wall (`s`) | Live Gate Events & Independent Full-Suite Verification |
|---|---|---|---|---|---|---|---|---|
| `dogfood-r5-aging` | 10 mod + 2 new (`+280/-11`) | `rcpt-1795637539-420b2d4` (**270/270 PASS**, `ratchet=PASS`) | `71 == 71` | `85 == 85` | **151,535** (`124,832 / 13,879 / 12,824`) | `5,394,432` | `863.7s` (`750.4s` main) | `HG-DONE-NO-RECEIPT` rescued `worker_done`; `hints=6`, `loop_warned=1`, `post_check_cache=6`. **Independent:** `lint` OK, `pyright=0`, `--check` 21 OK, `pytest` **1693 pass / 2 skip**, `web-check ok`. |
| `dogfood-r5-invoices` | 11 mod + 1 new (`+286/-7`) | `rcpt-1795637550-e32f78b` (**270/270 PASS**, `ratchet=PASS`) | `83 == 83` | `103 == 103` | **179,431** (`147,649 / 16,123 / 15,659`) | `8,285,696` | `884.7s` (`771.0s` main) | `HG-DONE-NO-RECEIPT` rescued `worker_done`; `hints=6`, `loop_warned=5`, `post_check_cache=7`. **Independent:** `lint` OK, `pyright=0`, `--check` 21 OK, `pytest` **1692 pass / 2 skip**, `web-check ok`. |
| `dogfood-r5-payouts` | 10 mod + 3 new (`+274/-33`) | `rcpt-1795637400-3608017` (**270/270 PASS**, `ratchet=PASS`) | `35` OTLP / `133` Export (`92` main + `41` across 3 subs) | `89` OTLP / `242` Export (`105` main + `137` subs) | **515,636** total (`265,801` main + `249,835` subs; OTLP pre-pause `183,179`) | `9,195,776` (`7,490,816` main) | `938.7s` | Nudge after clean-tree `HG-STOP-CLEAN-TREE` pause; proactive `verify`; `hints=6+6` sub/main, `loop_warned=0`, `post_check_cache=7`. **Independent:** `lint` OK, `pyright=0`, `--check` 21 OK, `pytest` **1694 pass / 2 skip**, `web-check ok`. |
| `dogfood-r5-approvals` | 17 mod (`+437/-49`) | `rcpt-1795638228-56c10ed` (**274/274 PASS**, `ratchet=SKIPPED`) | `167 == 167` | `183 == 183` | **532,327** (`486,815 / 20,475 / 25,037`) | `18,688,256` | `1434.3s` | `HG-LOOP-READ-3X` (`web/.reports/check.json`) + `HG-DONE-NO-RECEIPT` rescued `worker_done`; `hints=6`, `loop_warned=8`, `post_check_cache=11`. **Independent:** `lint` OK, `pyright=0`, `--check` 21 OK, `pytest` **1690 pass / 2 skip**, `web-check ok`. |

*(All 29 older `dogfood-*` worktrees were removed via `orca worktree rm` cleanly; temporary `.storage/r5_*.md` prompt files were removed.)*

---

## 5. Self-Check Results on `agent-harness`

After `b516cec` and `744cc47` on `/Users/shibuka/orca/agent-harness`:
- `cargo fmt --check` & `cargo clippy --workspace --all-targets -- -D warnings`: **PASS** (0 warnings).
- `mise run test-all`: `hkit-cli` **128+3**, `hkit-core` **91**, `test-adapters` (`bun test`) **26 pass / 0 fail**, `test-catalogs` **11**, `test-harness` **52**, `test-data-ml` **88**, `test-python` **OK**.
- `mise run ci-gate`, `cargo build --release`, `hkit install-user` (`~/.local/bin/hkit` + `~/.config/opencode/plugins/hkit.ts`), `hkit doctor --repo .` (`status: ok`), and `hkit verify --diff --ratchet --layer all` (**PASS**) all passed.

---

## 6. Findings & Follow-Up Directions (including `google-research/harness2`)

1. **`OpencodeTracer` Resume After Clean-Tree Idle (`r5-payouts`):** When OpenCode goes idle on an initially clean working tree (`HG-STOP-CLEAN-TREE`), `session.idle` invokes `tracer.finish()`, setting `agentEnded = true`. If a coordinator/user later nudges the same terminal (`orchestration send`), subsequent `llm.call` and `tool.call` spans are suppressed from `trace.otlp.json` (`35` OTLP vs `92` main / `133` total export). Resetting `agentEnded = false` (or reopening a segment span) upon new user/synthetic message activity in `adapters/opencode_plugin.ts` will restore 100% OTLP parity on multi-turn resumed runs.
2. **Baseline Rebasing & Ratchet:** `harness/golden/alti_efficiency_baseline.json` (`aging_buckets` @ `01694d0`) recorded `129,414` active tokens (`44` LLM, `65` tools). Clean `r5-aging` under `744cc47` already approaches that envelope (`151,535` active including cross-stack verification + receipt overhead while touching 12 files). Calibrating `ratchet` envelopes per-suite will prevent `SKIPPED` vs `PASS` ambiguity when extra integration tests are added (as in `r5-approvals`: 274 vs 270 tests).
3. **Architecture Reflection — `hkit` vs `google-research/harness2`:**
   - `hkit` focuses on **deterministic, fail-closed static & runtime guardrails** (Rust CLI, AST/hints, `loop_guard`, blake3-signed receipts, `verify_rules`, `post_checks`, OTLP observability) plus a static-config `self_improvement` AB loop.
   - `google-research/harness2` (`Harness²`) introduces **two-level recursive harnessing** for fixed-weight agents in open-world settings: (a) **Task-Level Recursion** (*Propose -> Probe -> Compose* over prompts, memory, subagents, tools, and plugins via behavioral contrast without ground-truth verifiers), and (b) **Harnessing-Level Recursion** (distilling generalizable lessons from task adaptations back into shared harness artifacts).
   - **Next evaluation step:** Assess whether `agent-harness`'s `self_improvement` / curation pipeline should adopt `Harness²`-style *contrastive trace-driven Propose-Probe-Compose* over skills/prompts/`harness.yaml` while preserving `hkit`'s deterministic Rust/receipt/guardrail floor as non-negotiable invariants.
