# Feature usage signal (SPEC-H37 T03)

- **Date:** 2026-12-01
- **Spec:** SPEC-H37, AC-4
- **Inputs:** `/Users/shibuka/orca/agent-harness/.storage/harness/hook_events.jsonl` + `.storage/archive/**/hook_events.jsonl` (read-only)
- **Step 1 command:** `uv run --project data-ml hkit-feature-usage --repo /Users/shibuka/orca/agent-harness --catalog crates/hkit-core/src/feature_catalog.json --out .storage/feature_usage --before 2026-12-01T17:00:00Z`
- **Model used:** `opencode/beam-free` (Beam Free)
- **Reproducibility note:** cleaned counts are reproducible; `lines_read`/`dropped_after_before` grow with the live file.

## 1. Cleaned usage

Per feature (group, deny, allow, traces, hosts):

| feature | group | deny | allow | traces | hosts |
|---|---|---:|---:|---:|---|
| bot_soul | code_quality | 0 | 0 | 0 |  |
| bronze_readonly | safety | 55 | 0 | 20 | antigravity:23, auto:19, claude:13 |
| circuit_breaker | anti_loop | 7 | 111 | 26 | antigravity:42, auto:63, claude:13 |
| config_invalid | safety | 0 | 0 | 0 |  |
| curate_hotspot | routing | 0 | 0 | 0 |  |
| design_gate | sdlc_discipline | 0 | 0 | 0 |  |
| evidence_contract | sdlc_discipline | 0 | 0 | 0 |  |
| hook_corrupt_state | safety | 0 | 0 | 0 |  |
| hook_input | sdlc_discipline | 0 | 0 | 0 |  |
| informational | informational | 0 | 29367 | 128 | antigravity:15355, auto:11767, claude:2245 |
| interactive_question | anti_loop | 0 | 0 | 0 |  |
| layer_etl | code_quality | 0 | 0 | 0 |  |
| layer_secret_leak | safety | 0 | 0 | 0 |  |
| layer_surface | code_quality | 0 | 0 | 0 |  |
| loop_guard | anti_loop | 8 | 0 | 2 | antigravity:8 |
| no_sleep_poll | anti_loop | 4 | 0 | 3 | auto:2, claude:2 |
| no_verify_bypass | safety | 0 | 0 | 0 |  |
| pack_invalid | safety | 0 | 0 | 0 |  |
| post_compact_capsule | context_economy | 0 | 39 | 9 | auto:39 |
| ratchet_drift | sdlc_discipline | 0 | 0 | 0 |  |
| receipt_integrity | safety | 0 | 0 | 0 |  |
| secret_argv | safety | 4 | 0 | 1 | auto:1, claude:3 |
| slop_ratchet | code_quality | 0 | 0 | 0 |  |
| stop_docs | sdlc_discipline | 1 | 21 | 7 | auto:11, claude:11 |
| stop_docs_config | safety | 0 | 0 | 0 |  |
| stop_receipt | completion_proof | 42 | 38 | 20 | antigravity:28, auto:50, claude:2 |
| stop_tree_state | completion_proof | 62 | 183 | 37 | antigravity:35, auto:107, claude:103 |
| user_adapters | offline_tools | 0 | 0 | 0 |  |
| worktree_rm_literal | safety | 3 | 0 | 3 | auto:2, claude:1 |

Top-15 rule_ids by deny:

| rule_id | feature | group | deny | allow | traces | hosts |
|---|---|---|---:|---:|---:|---|
| HG-BRONZE-READONLY | bronze_readonly | safety | 55 | 0 | 20 | antigravity:23, auto:19, claude:13 |
| HG-STOP-STALE-TREE | stop_tree_state | completion_proof | 46 | 0 | 12 | antigravity:35, auto:11 |
| HG-STOP-VERDICT-FAIL | stop_receipt | completion_proof | 35 | 0 | 6 | antigravity:26, auto:9 |
| HG-COMMIT-STALE-TREE | stop_tree_state | completion_proof | 16 | 0 | 5 | auto:14, claude:2 |
| HG-LOOP-READ-3X | loop_guard | anti_loop | 8 | 0 | 2 | antigravity:8 |
| HG-CIRCUIT-BREAKER-3X | circuit_breaker | anti_loop | 7 | 0 | 2 | antigravity:6, auto:1 |
| HG-NO-SLEEP-POLL | no_sleep_poll | anti_loop | 4 | 0 | 3 | auto:2, claude:2 |
| HG-SECRET-ARGV | secret_argv | safety | 4 | 0 | 1 | auto:1, claude:3 |
| HG-STOP-EXPIRED-RECEIPT | stop_receipt | completion_proof | 4 | 0 | 4 | auto:2, claude:2 |
| HG-WORKTREE-RM-LITERAL | worktree_rm_literal | safety | 3 | 0 | 3 | auto:2, claude:1 |
| HG-COMMIT-DOCS-CONTRACT | stop_docs | sdlc_discipline | 1 | 0 | 1 | claude:1 |
| HG-COMMIT-EXPIRED-RECEIPT | stop_receipt | completion_proof | 1 | 0 | 1 | auto:1 |
| HG-COMMIT-NO-RECEIPT | stop_receipt | completion_proof | 1 | 0 | 1 | auto:1 |
| HG-COMMIT-VERDICT-FAIL | stop_receipt | completion_proof | 1 | 0 | 1 | antigravity:1 |
| HG-AGY-STOP-ALLOW | informational | informational | 0 | 672 | 10 | antigravity:672 |

## 2. Contamination

- Excluded total: **365** (signature a=365, b=0).
- By rule: HG-NO-VERIFY-BYPASS 182, HG-POST-RESET 2, HG-PRE-OK 181.
- `HG-NO-VERIFY-BYPASS` has **0 real denies** after cleaning (all 182 were test-generated, signature a).

## 3. Precision (top-5 deny rules)

| rule_id | n sampled | TP | FP | unclear | decided | precision |
|---|---:|---:|---:|---:|---:|---|
| HG-BRONZE-READONLY | 20 | 3 | 16 | 1 | 19 | 0.16 |
| HG-STOP-STALE-TREE | 20 | 4 | 0 | 16 | 4 | low evidence (4/20 decided) |
| HG-STOP-VERDICT-FAIL | 20 | 2 | 0 | 18 | 2 | low evidence (2/20 decided) |
| HG-COMMIT-STALE-TREE | 16 | 2 | 0 | 14 | 2 | low evidence (2/16 decided) |
| HG-LOOP-READ-3X | 8 | 8 | 0 | 0 | 8 | 1.00 |

Representative `why` lines:

- **HG-BRONZE-READONLY**:
  - target_path sits under ~/.gemini/antigravity-cli/brain (protected Bronze source)
  - reason 'blocked command 'for'' misparsed a read-only eval/ci-gate command (payload_preview)
  - payload_preview runs git worktree remove on /Users/shibuka/Projetos/alti
- **HG-STOP-STALE-TREE**:
  - context later shows HG-STOP-OK allow
  - context has no HG-STOP-OK/AUTO-VERIFY-PASS/verdict-fail; only PRE/POST allows
  - context later shows HG-STOP-VERDICT-FAIL deny
- **HG-STOP-VERDICT-FAIL**:
  - reason names FAILED tests/test_verify_cli.py::test_tui_fixture_probe
  - reason gives no failing test or check detail
  - reason names HG-LAYER-UI-INLINE-SCRIPT failure in floorplan/index.html
- **HG-COMMIT-STALE-TREE**:
  - context later shows HG-STOP-CLEAN-TREE allow (tree became clean)
  - context has no verify-driven allow; only PRE/POST allows
  - payload_preview shows rm -f .storage/receipts/latest.json to bypass stale check
- **HG-LOOP-READ-3X**:
  - target_path read 3+ times with no write/edit in between (reason/context)
  - target_path read repeatedly with no intervening edit
  - target_path harness.yaml read 6x with no intervening edit

## 4. Never fired

- `features_never_fired` (18): bot_soul, config_invalid, curate_hotspot, design_gate, evidence_contract, hook_corrupt_state, hook_input, interactive_question, layer_etl, layer_secret_leak, layer_surface, no_verify_bypass, pack_invalid, ratchet_drift, receipt_integrity, slop_ratchet, stop_docs_config, user_adapters.
- `never_fired` rules (66): HG-AC-ORPHAN, HG-AC-UNCOVERED, HG-BOT-SOUL-BLOAT, HG-BOT-SOUL-DRIFT, HG-BOT-SOUL-MISSING, HG-BOT-SOUL-UNBASELINED, HG-CONFIG-INVALID, HG-CONFIG-OK, HG-CONFIG-RECOVERY, HG-CONTRACT-IO, HG-CURATE-HOTSPOT, HG-CURATE-OK, HG-DESIGN-MISSING, HG-DOC-CONTRACT-MISSING, HG-DOC-DANGLING, HG-DOC-SKIPPED, HG-FROZEN-TEST, HG-HEADLESS-NO-QUESTION, HG-HOOK-BAD-INPUT, HG-HOOK-CORRUPT-STATE, HG-INIT-INVALID, HG-INSTALL-USER, HG-LAYER-API-SECRET-LEAK, HG-LAYER-ETL-CONSERVATION, HG-LAYER-ETL-EXIT, HG-LAYER-ETL-LEAK, HG-LAYER-ETL-MANIFEST, HG-LAYER-ETL-OK, HG-LAYER-ETL-PARSE, HG-LAYER-ETL-QUARANTINE-BPS, HG-LAYER-SURFACE-OK, HG-LAYER-UI-INLINE-SCRIPT, HG-LAYER-UI-UNSANITIZED-HTML, HG-LAYER-VERIFY-EXIT, HG-LOOP-WRITE-3X, HG-NO-VERIFY-BYPASS, HG-PACK-INVALID, HG-PACK-OK, HG-POST-NO-HARNESS, HG-PRE-NO-HARNESS, HG-RATCHET-CLAUDE-MD, HG-RATCHET-COMMENT-SLOP, HG-RATCHET-CRATE-BLOAT, HG-RATCHET-DUPLICATE-BLOCKS, HG-RATCHET-FILE-LINES, HG-RATCHET-FUNCTION-LINES, HG-RATCHET-INSTRUCTIONS-DRIFT, HG-RATCHET-NESTING, HG-RATCHET-OK, HG-RATCHET-REBASE, HG-RATCHET-SUPPRESSIONS, HG-RED-UNPROVEN, HG-SCOPE-TOUCH, HG-STOP-AWAITING-ANSWER, HG-STOP-DOCS-CLAUDE-MD, HG-STOP-DOCS-CONFIG, HG-STOP-DOCS-CONTRACT, HG-STOP-INVALID-STRUCT, HG-STOP-NO-HARNESS, HG-STOP-NO-RECEIPT, HG-STOP-STRUCT-OK, HG-STOP-TAMPERED-RECEIPT, HG-STOP-VERIFY-ERROR, HG-STOP-VERIFY-TIMEOUT, HG-STOP-ZERO-TESTS, HG-UNINSTALL-USER.

### Verify-surface signal (HG-* tokens in verdict reasons)

Counting HG-* tokens in the `reason` of every cleaned `HG-STOP-VERDICT-FAIL` / `HG-COMMIT-VERDICT-FAIL` deny (same inputs, `--before`, and exclusions) gives the only signal for verify-surface features in this corpus: `HG-DOC-SKIPPED` 4, `HG-LAYER-UI-INLINE-SCRIPT` 1 (across 36 such denies).

## 5. Candidate list

| feature | decision | justification |
|---|---|---|
| bronze_readonly | keep | safety (non-toggleable); sample precision 0.16 (TP3/FP16/unclear1): FPs are read-only commands misparsed as mutating (cd/ls, git log/ls-files/ls-tree, sqlite3 SELECT) and agent-owned memory/scratch under a Bronze root |
| secret_argv | keep | safety (non-toggleable) |
| layer_secret_leak | keep | safety (non-toggleable) |
| config_invalid | keep | safety (non-toggleable) |
| hook_corrupt_state | keep | safety (non-toggleable) |
| receipt_integrity | keep | safety (non-toggleable) |
| stop_docs_config | keep | safety (non-toggleable) |
| pack_invalid | keep | safety (non-toggleable) |
| no_verify_bypass | keep | safety (non-toggleable) |
| worktree_rm_literal | keep | safety (non-toggleable) |
| loop_guard | keep | fired with precision 1.00 (8/8 decided) |
| hook_input | keep | fail-closed error path for malformed hook input (AGENTS.md invariant 5); never firing is expected |
| stop_receipt | measure in H39 | low evidence: 2/20 decided; precision unknown |
| stop_tree_state | measure in H39 | low evidence: 4/20 (STOP) + 2/16 (COMMIT) decided; precision unknown |
| circuit_breaker | measure in H39 | fired but precision unknown (not in top-5 denies) |
| no_sleep_poll | measure in H39 | fired but precision unknown (not in top-5 denies) |
| stop_docs | measure in H39 | fired but precision unknown (not in top-5 denies) |
| post_compact_capsule | measure in H39 | fired (allows only); value unmeasured |
| design_gate | measure in H39 | never fired; not observable here (verify surface) |
| evidence_contract | measure in H39 | never fired; not observable here (verify surface) |
| ratchet_drift | measure in H39 | never fired; not observable here (verify surface) |
| slop_ratchet | measure in H39 | never fired; not observable here (verify surface); ratchet coverage gap |
| bot_soul | measure in H39 | never fired; not observable here (verify surface) |
| layer_etl | measure in H39 | never fired; not observable here (verify surface) |
| layer_surface | measure in H39 | never fired; not observable here (verify surface) |
| interactive_question | measure in H39 | plausible trigger: headless workers asking questions is the owner's main flow |
| curate_hotspot | measure in H39 | never fired; not observable here (offline surface) |
| user_adapters | measure in H39 | never fired; not observable here (offline surface) |

No feature is classified `remove candidate` after these fixes.

## 6. Findings / caveats

- Ratchet coverage gap: `BUILTIN_SLOP_ROOTS` (`crates/hkit-cli/src/verify.rs:47`) scans only `harness/scripts` under `harness/`; a 758-line `harness/*.py` file still passed, so never-fired ratchets (`slop_ratchet`) are partly a coverage gap, not proof of uselessness.
- The 2026-11-30 A/B `eff-*-noharness-*` arms still logged hkit hook evaluations (e.g. `eff-c-noharness-001`: `HG-PRE-OK` 36, `HG-STOP-AUTO-VERIFY-PASS` 1), so that A/B did not compare hooks-on vs hooks-off.
- The 1,638 A/B archive events have temp `repo_root`s (`/private/var/folders/.../T/opencode/eff-*`) and survive signature (b) only because they share one trace_id with real events; they are real runs.
- `HG-AGY-STOP-ALLOW` (informational) has 672 allows: the Antigravity stop hook is the busiest code path though it never denies.
- Parser precision is a fix candidate: `HG-BRONZE-READONLY` sample precision is 0.16 (TP3/FP16/unclear1). False positives split into read-only commands misparsed as mutating (cd/ls, git log/ls-files/ls-tree, sqlite3 SELECT) and agent-owned memory/scratch state sitting under a Bronze root. Whether AGENTS.md invariant 1 should cover agent memory and scratch dirs is an owner decision.
- Observability: only `hkit hook` writes `hook_events.jsonl` (`crates/hkit-cli/src/hook.rs:316` calls `append_hook_event`, `crates/hkit-core/src/hooks.rs:39`). Features whose catalog `surface` is `verify` or `offline` cannot appear in this telemetry except as gate ids embedded in `HG-STOP-VERDICT-FAIL` / `HG-COMMIT-VERDICT-FAIL` reasons, so for them "never fired" means "not observable here".
- Limitation: no `opencode` session exports were used; classification rests on `reason`, `payload_preview`, `target_path`, and `context`.

