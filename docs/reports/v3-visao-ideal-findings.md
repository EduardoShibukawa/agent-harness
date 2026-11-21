# `V3 / Visão Ideal` — De-Slop Ratchet, Local Laya (`escalate_only`) & Language Packs

> **Bronze Integrity:** 100% read-only over `/Users/shibuka/orca/workspaces/alti/grouper`, `~/.local/share/opencode/opencode.db` (`?mode=ro`), and `~/.claude/projects/*alti*` (`git -C /Users/shibuka/orca/workspaces/alti/grouper status --porcelain` = `0` lines).

## 1. 2nd Measured De-Slop & Ratchet Cycle (Before / After)

All three former Token Tax hotspots (`> 800` lines) were compacted in place without shallow wrapper modules or lint suppressions (`suppression_count = 0`, `crate_count = 2`, `CLAUDE.md = 31` lines):

| File / Metric | Before (`V2` / `f90975b`) | After (`V3` / `Visão Ideal`) | Curate / Ratchet Status |
| :--- | :---: | :---: | :--- |
| `data-ml/src/hkit_data/medallion.py` | `1,358` lines | **`786` lines** (`-42.1%`) | `HG-CURATE-OK` (`<= 790`) |
| `crates/hkit-core/src/lib.rs` | `1,640` lines | **`786` lines** (`-52.1%`) | `HG-CURATE-OK` (`<= 800`) |
| `crates/hkit-cli/src/main.rs` | `1,464` lines | **`779` lines** (`-46.8%`) | `HG-CURATE-OK` (`<= 800`) |
| `.storage/slop-baseline.json` `max_file_lines` | `1,453` (`1,640` live) | **`786`** | Ratchet lowered & updated (`PASS`) |

## 2. Local Laya (`escalate_only`) Calibration & Sans-IO Policy

- **Deterministic Gold Calibration (`build_laya_calibration` + `hkit-medallion laya-calibrate`):**
  - Computed directly from `1,920` Bronze/Gold sessions (`gold/routing_outcomes.parquet` + `gold/session_signals.parquet`) and emitted to `.storage/medallion/gold/laya_weights.json` (and `laya_calibration.json`):
  - `mode = "escalate_only"`, `sample_size = 1920`, `error_weight_bps = 760`, `thrash_weight_bps = 513`, `deny_weight_bps = 506`, `rework_weight_bps = 500`, `escalate_threshold_bps = 760`.
- **Sans-IO Core (`evaluate_laya_escalation` in `crates/hkit-core/src/lib.rs`):**
  - Uses saturating integer arithmetic (`risk_score_bps`), operates strictly `escalate_only` (`FastScout -> BulkCoder -> FrontierReasoner`), **never** downgrades `FrontierReasoner` or `ArchReviewer`, and triggers a fail-safe escalation fallback whenever `sample_size < 200`.
- **CLI Integration (`hkit route --laya-escalate` & `hkit curate`):**
  - `./target/release/hkit route --pool bulk_coder --laya-escalate --repo /Users/shibuka/orca/agent-harness` loads `sample_size = 1920` (`fallback_triggered = false`, `risk_score_bps = 0 < 760`) and routes to `primary = "cent-ai/hy4-flash-free"`, `fallback = "opencode/hy4-flash-free"` (`880` candidates).

## 3. 3 Declarative Language Packs (`packs/*.json`)

| Pack | Lines | Extensions | Verify Commands | Validation |
| :--- | :---: | :--- | :--- | :--- |
| `packs/rust.json` | `7` (`<= 25`) | `[".rs"]` | `cargo clippy --all-targets -- -D warnings`, `cargo test` | `HG-PACK-OK` |
| `packs/python.json` | `7` (`<= 25`) | `[".py"]` | `uv run ruff check .`, `uv run pytest -q` | `HG-PACK-OK` |
| `packs/typescript.json` | `7` (`<= 25`) | `[".ts", ".tsx", ".js", ".jsx"]` | `npx tsc --noEmit` | `HG-PACK-OK` |

## 4. Cross-Model Audit & Mutation Proof (`Gate 0/1/2`)

- **Delegated `$0` Child Workers:** `V3.1` (`30095d3`, `ctx_da71f16c7448`) and `V3.2` (`b59987b` + `076406e`, `ctx_ce604e59e0c3` / `ctx_4e5c6b486b61`) executed by `opencode` (`cent-ai/hy4-flash-free`) in isolated child worktrees.
- **Cross-Model Defect Caught & Fixed:** Argon's Gate 0/1/2 integration audit caught that `#[serde(alias = "*_weight")]` on `LayaWeights` rejected dual-key `laya_weights.json` (`duplicate field`) and caused silent fallback to `sample_size = 0`; resolved cleanly in `076406e` (`ctx_4e5c6b486b61`) with `MapDeserializer` + `serde_json::from_str` regression tests.
- **Verification & Mutation Check:** `20/20` tests PASS (`12` `hkit-core` + `1` `hkit-cli` + `7` `data-ml` pytest), `cargo clippy --all-targets -- -D warnings` and `ruff check .` clean, `0` `# noqa`/`#[allow(`/`unwrap`/`expect`/`panic`/`unsafe`. Mutating `ModelPool::FastScout => (ModelPool::BulkCoder, true)` inside `evaluate_laya_escalation` killed `cargo test -p hkit-core` (`MUTATION_EXIT=101`, `2` tests failed) before clean restoration.

## 5. `V3.4 Hardening` — Independent Audit Remediation (`4 P0` + `5 P1`)

Following independent adversarial validation at `4fa77c5`, all 4 P0 blockers and 5 P1 hardening items were resolved via delegated `$0` child workers (`opencode` `cent-ai/hy4-flash-free`) and cross-model audited by Neon/Argon:

- **P0-1 (Zero Minification + Mandatory Format Gates):** Split monoliths into cohesive formatted submodules instead of horizontal compression:
  - `crates/hkit-core/src/`: `hooks.rs` (`591L`), `lib.rs` (`502L`), `route.rs` (`587L`), `verify.rs` (`377L`) — all `<= 650L` under `cargo fmt --all -- --check` (`2` crates preserved).
  - `crates/hkit-cli/src/`: `hook.rs` (`279L`), `main.rs` (`644L`), `route.rs` (`441L`), `verify.rs` (`617L`) — all `<= 650L` under `cargo fmt --all -- --check`.
  - `data-ml/src/hkit_data/`: `medallion.py` (`738L`) + `reporting.py` (`669L`) (`<= 750L` under `uv run ruff format --check .`, SQL multi-line literals intact, `test_medallion.py` `411L`).
  - `hkit verify` now executes `cargo fmt --all -- --check` and `uv run ruff format --check .` automatically, and `.storage/slop-baseline.json` records `max_file_lines = 738`, `suppression_count = 0`, `crate_count = 2`, `claude_md_lines = 31`.
- **P0-2 (`hkit` on `PATH`):** Built release binary and installed to `/Users/shibuka/.local/bin/hkit` (`which hkit` resolves; bare `hkit hook pre`, `hkit curate --repo .`, `hkit route --repo .`, `hkit verify`, and `hkit hook stop` all exit `0`).
- **P0-3 (`canonical_repo` for `--repo .`):** `fs::canonicalize` applied across `load_hit_rate_bps`, `load_module_health_hotspots`, `check_layers` (`etl`), `load_laya_weights`, `run_route`, `run_curate`, and `run_verify`; `hkit curate --repo .` loads Gold hotspots and `hkit route --pool bulk_coder --repo .` loads Gold `hit_rate_bps`.
- **P0-4 (Active `packs/*.json`):** `packs/{rust,python,typescript}.json` now drive both `suppression_markers` in `collect_slop_metrics` and stack execution in `run_verify` (`tsconfig.json` detection + fail-closed `HG-PACK-INVALID`); `schemas/evidence_receipt.schema.json` accepts `"typescript"` in `stacks_checked` and `"SKIPPED"` in `ratchet_status`.
- **P1-1 (Laya Math & Resettable `HookState`):** `build_laya_calibration` calibrates all 4 signals from `session_signals.parquet` cross-checked with `routing_outcomes.parquet` (`sample_size = 1924`, `error = 433`, `thrash = 377`, `deny = 352`, `rework = 387`, `escalate_threshold_bps = 866 = 2 * max`); `HookState` adds `recent_denies`, `thrash_count`, `rework_count` (reset on `hkit verify` PASS, preserving `total_denies`).
- **P1-2 (Real ETL Conservation Manifest):** `run_medallion()` emits `.storage/medallion/manifest.json` (`bronze_ingested = 2144 = 2143 silver + 1 quarantine`, `conservation_ok = true`, checksums + UTC timestamp), verified by `hkit verify --layer etl` against live DuckDB row counts (`HG-LAYER-ETL-MANIFEST` fail-closed).
- **P1-3 (Receipt Tamper, Untracked Hashing, Honest Ratchet, Inline Bronze Guard):** `ratchet_status = "SKIPPED"` when ratchet is disabled; `compute_working_tree_hash` hashes sorted `git ls-files --others --exclude-standard` contents; `evaluate_stop_gate` recomputes canonical `receipt_hash` (`HG-STOP-TAMPERED-RECEIPT`, `exit 2`); `evaluate_pre_tool_use` blocks inline interpreters referencing Bronze (`python3 -c 'open("/Users/shibuka/orca/workspaces/alti/grouper/x","w")'` -> `exit 2`, `HG-BRONZE-READONLY`).
- **P1-4 (`frontier_reasoner` Classification & Cross-Provider Fallback):** `classify_discovered_model` tiers frontier families (`opus`/`argon`/`gemini-4`/`gpt-5`/`gpt-6`/`o3` = tier 5; `sonnet`/`fable`/`codex` = tier 4), selecting `opencode/claude-fable-5-2` with cross-provider fallback `opencode-go/gpt-6-luna` on `hkit route --pool frontier_reasoner --repo .`.
- **Verification & Mutation Proof:** `30/30` tests PASS (`18` `hkit-core` + `5` `hkit-cli` + `7` `pytest`), `cargo fmt --all -- --check` + `clippy` + `ruff format --check .` + `ruff check .` clean; mutating `evaluate_stop_gate`'s `receipt_hash` verification in `crates/hkit-core/src/hooks.rs` killed `cargo test -p hkit-core` (`MUTATION_EXIT=101`, `test_stop_gate_fail_closed_invariants_and_tamper` failed) before clean restore.
