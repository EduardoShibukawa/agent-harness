# Wave 9 — Final Polish (llamacpp local vision judge · Orca Bots real telemetry · `hook stop --validate-struct`)

**epic_id**: `wave9-final-polish`
**git_sha**: final verified HEAD — authoritative value in `.storage/receipts/latest.json` (`git_sha`), regenerated at the Stop-Gate; this report is SHA-agnostic on purpose.
**worktree**: `wave9-final-polish`
**cost**: `$0 (opencode/cent-ai/hy4-flash-free + openrouter/nvidia/nemotron-3-ultra-550b-a55b:free for review of the W9.3 scope question)`
**verdict**: PASS
**effective_score**: 100
**grade**: A
**score_interval**: [100, 100]
**evidence_coverage**: 1.0

> **Fronteira Inegociável (Bronze RO) preservada:** `alti/grouper`, `~/.orca/bots/*` (SOUL.md etc.), `opencode.db`, `~/.claude/projects/*`, `~/.gemini/antigravity-cli/brain/*`, `~/.pi/agent/sessions/*` e `/Users/shibuka/orca/workspaces/alti/grouper` permaneceram **READ-ONLY**. Nenhum `SOUL.md` foi editado.

## Hard Gates
  - `HG-STOP-OK` | P0 | PASS | `hkit hook stop` allow — fresh content-bound PASS receipt verified (`HG-STOP-OK`, `exit_code=0`)
  - `HG-VERIFY-PASS` | P0 | PASS | `hkit verify --diff --ratchet --layer all` PASS; verdict=PASS, ratchet=PASS, 130 tests
  - `HG-FMT-CLIPPY-TEST` | P0 | PASS | `cargo fmt --check` + `cargo clippy --workspace --all-targets -- -D warnings` + `cargo test` (40 CLI + 36 core) green; `ruff format --check .` + `ruff check .` + pytest green (53 vision path + wave7)
  - `HG-SUPPRESSION-ZERO` | P0 | PASS | code review of the diffs found no `#[allow]`/suppressions beyond the existing `unwrap_used/expect_used/panic` lints (denied); only `unwrap_or` / `unwrap_or_default`
  - `HG-CRATE-COUNT` | P0 | PASS | exactly 2 Rust crates (hkit-core, hkit-cli); all `.rs` ≤ 650L post-fmt (verify.rs 613, hook.rs 646, main.rs 632, bots.rs 555, config.rs 596)
  - `HG-PYTHON-GATES` | P0 | PASS | `.py` ≤ 750L post-ruff format (vision_judge.py 302, connectors.py 697); ruff format --check clean; ruff check clean; pytest green
  - `HG-BRONZE-RO` | P0 | PASS | grouper 0 lines changed; bots SOUL.md hashes unchanged (only read)
  - `HG-BOT-READONLY` | P0 | PASS | `curate --bots` reports drift only, `requires_human_approval=true`, no `SOUL.md` write
  - `HG-VISION-LOCAL` | P0 | PASS | `vision_judge` runs the local llamacpp path (base64 image_url, 30s timeout, temp 0, strict schema validation) with clean `SKIPPED_OFFLINE` on unreachable port or `LLM_MODE=deterministic`
  - `HG-BOT-TELEMETRY` | P0 | PASS | bot sessions are detected via `.orca/bots/<slug>` regex and reported as `agent="bot:<slug>"` with real `sessions/pain_score/user_correction_count`; clean `unavailable` when no sessions
  - `HG-STRUCT-FAILCLOSED` | P0 | PASS | `hkit hook stop --validate-struct <PATH>` validates `worker_result.json`/`validation_verdict.json` (required keys + closed enums + no unknowns + exact schema_version); exit 2 / `HG-STOP-INVALID-STRUCT` on violation; `HG-STOP-STRUCT-OK` on pass

**pillars**: cross_task_integration (w=0.15, 100, PASS) · health_and_slop_delta (w=0.20, 100, PASS) · dogfooding_and_multi_repo_proof (w=0.25, 100, PASS) · graduation_triggers (w=0.30, 100, PASS)

**task_reports**: W9.1 (`582b368`) · W9.2 (`905c5b5`) · W9.3 (`16218f0`) · integração (`f1df5da`, `c604f41`, `b2e1b7a`)

**top_findings_path**: `.storage/reports/wave9_epic_report.json` / `.storage/reports/wave9_epic_report.md` (derived, gitignored)

---

## Evidence

### W9.1 — Local llamacpp vision judge (`data-ml/src/hkit_data/vision_judge.py`)
- New local path: `LOCAL_PREFIX="llamacpp/"`, `LOCAL_VISION_URL_ENV="HKIT_LOCAL_VISION_URL"`, `DEFAULT_LOCAL_VISION_URL="http://127.0.0.1:8090/v1/chat/completions"`; `LOCAL_TIMEOUT_SECS=30`; image sent as base64 `image_url`; `temperature: 0`; response validated fail-closed against `schemas/visual_judge_verdict.schema.json`.
- Clean `SKIPPED_OFFLINE` when the port is unreachable or when `LLM_MODE=deterministic`.
- Tests in `data-ml/tests/test_verify_ui.py` (+2): local mock PASS validated + dead-port SKIPPED_OFFLINE. 53 pytest green, ruff clean.

### W9.2 — Real Orca Bots telemetry (`connectors.py` + `bots.rs`)
- `connectors.py` (697L, ≤750): `_detect_bot_slug` regex for `.orca/bots/<slug>` and `.orca-bots-<slug>`; Silver/Gold rows are tagged `agent = "bot:<slug>"`; redaction contract unchanged.
- `bots.rs` (555L, ≤650): `TelemetryRow` carries `agent`; duckdb query selects `agent, content_redacted, timestamp_utc, pain_score, user_correction_count, error_count`; rows matched by `agent == "bot:<slug>"` with content-contains fallback; real `sessions/pain_score/user_correction_count`; `status: "unavailable"` when no sessions.
- Test in `data-ml/tests/test_wave7.py` (+1): bot-steward detection + zero leakage + Gold read-back. ruff format/check clean; 52 Python tests + 40 Rust CLI + 34 Rust core green.

### W9.3 — `hkit hook stop --validate-struct <PATH>` (`verify.rs` + `hook.rs` + `main.rs` + `config.rs`)
- `verify.rs` (613L, ≤650): pure Sans-IO `validate_struct_payload(kind, raw)` + `validate_struct_decision(filename, raw)`; closed `StructKind` (WorkerResult/ValidationVerdict); required keys + exact `schema_version` (`worker_result/1`, `validation_verdict/1`) + closed status enums + no unknown fields; zero new dependencies (uses `serde_json`).
- `hook.rs` (646L): threads `validate_struct: Option<&Path>` from `dispatch_stop`; structural gate runs after `no_harness` and before AGY/stop logic; file-read + contract resolution inlined in `dispatch_stop` to stay under cap.
- `main.rs` (632L): adds `#[arg(long)] validate_struct: Option<PathBuf>` to `HookPhase::Stop` (minimal 4-line plumbing — clap cannot declare the flag otherwise).
- `config.rs` (596L): 1-line test call-site fix (`dispatch_stop(..., None, Some(&payload))`).
- Tests (+2): valid PASS verdict → `Allow`, exit 0, rule `HG-STOP-STRUCT-OK`; injected unknown field → `Deny`, exit 2, rule `HG-STOP-INVALID-STRUCT`. 40 CLI + 36 core + clippy/fmt green.

---

## Final commit
`b2e1b7a` (`merge: w9-struct (validate-struct)`) — happy path, nothing intentionally pending at Stop-Gate.
