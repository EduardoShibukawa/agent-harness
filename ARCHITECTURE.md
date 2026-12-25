# Architecture — `agent-harness` (`hkit`)

## 1. Purpose & Design Thesis
`agent-harness` (`hkit`) is a cross-provider engineering harness built on three principles:
1. **Contract-First:** Canonical JSON Schemas are the single source of truth across Rust, Python, and TypeScript.
2. **Functional Core, Imperative Shell (Sans-IO):** Deterministic policy, scoring, routing, LSP framing, ratchet, layer checks, and code-intel live in pure functions; I/O, CLI invocation, and DuckDB/Parquet stores live at thin boundaries.
3. **Evidence-Driven Evolution:** Features enter only after real pain is measured in our own dogfooding (`agent-harness`) and benchmark corpus (`alti`).

## 2. Current Physical Map (`Wave 8 + E1–E4: Roles/Skills, Live L3, Bot Governance, Judge/Harness2/Experience Library`)

```text
~/orca/agent-harness/
├── AGENTS.md                 # Canonical entry map & hard invariants (<= 80 lines)
├── CLAUDE.md                 # One-line @AGENTS.md import stub
├── ARCHITECTURE.md           # This physical layout & dependency DAG
├── VISION_AND_MVP.md         # Horizon roadmap (MVP-0 -> Visão Ideal)
├── CONVENTIONS.md            # Minimalism, anti-test-bloat, and anti-slop rules
├── .harness/config.yaml      # Canonical dogfooding portability contract (`schemas/harness_config.schema.json`); per-app overrides in `.harness/<app>/config.yaml`; legacy `harness.yaml` fallback. See `docs/status/ESTADO-ATUAL.md` for the V2/ADLC state.
├── Cargo.toml                # Rust workspace (strictly 2 crates)
├── crates/
│   ├── hkit-core/src/        # 100% Sans-IO pure decision core (<= 750L per file formatted)
│   │   ├── lib.rs            # Shared types, DiscoveredModel (+runtime), DEFAULT_PROTECTED_PATHS, core tests
│   │   ├── config.rs         # Pure YAML-subset/JSON parser + fail-closed `HarnessConfig` validator
│   │   ├── hooks.rs          # PreToolUse boundary guards, Stop gate, AGY `should_agy_stop_continue`, 3x breaker
│   │   ├── intel.rs          # Compact JIT context model, diagnostic types, bounded formatter
│   │   ├── quota.rs          # Live Orca `rateLimits` snapshot, `--exclude-family`, `--free-only`/`--runtime` filters
│   │   ├── route.rs          # Pool routing, unverified PAYG guard, escalate_only Laya, curation hotspots
│   │   ├── verify.rs         # Output cap, budget-aware anti-slop ratchet, ETL/UI-API layers, symbols, packs
│   │   ├── contract.rs       # Pure doc-chain, AC-coverage, RED-proof and task-diff contract gates
│   │   ├── comment.rs        # Pure comment-slop classifier feeding the ratchet
│   │   ├── failing_checks.rs # Pure extraction of failing test and check names from command output (AH-I002-S01)
│   │   ├── autoresearch.rs   # Autoresearch supervisor core: program contract, scope verdict, keep-or-revert decision, ledger row (AH-I011-S01)
│   │   ├── autoresearch_proposer.rs # Model proposer core: prompt, context-size check, request body, answer parsing (AH-I011-S02)
│   │   └── output.rs         # Output modes, compact failure signals, hints, `DREAM_CONTRACT_MAJOR`
│   └── hkit-cli/src/         # Thin synchronous Rust CLI shell (`~/.local/bin/hkit`, <= 750L per file formatted)
│       ├── main.rs           # Clap dispatch (`hook`, `verify`, `intel`, `route`, `run*`/`ptop`, `curate`, `doctor`, `mise`, `init`, `attach`) + `hkit-*` plugin dispatcher + `hkit-dream` contract probe
│       ├── config.rs         # `.harness/config.yaml` (legacy `harness.yaml`) loader + merge, `init`, `attach`/`detach`, global `install-user`/`uninstall-user`, `doctor`
│       ├── hook.rs           # Standard + AGY `--host` hook runner, `--require-harness-yaml`, deny tracking, `blake3` tree hash
│       ├── intel.rs          # Static symbols, fast subproject `ruff` diagnostics, co-change hotspots, JIT delta
│       ├── verify.rs         # `.harness/config.yaml` (legacy fallback) + packs loader, 1-level subdir discovery, `history.jsonl` receipts, ratchet
│       ├── ratchet_base.rs   # Ratchet reference measured on the merge-base with `origin/main` (AH-I002-S09)
│       ├── autoresearch.rs   # Autoresearch supervisor shell: best tree, candidate worktree, Seatbelt profiles, gates, bench, ledger (AH-I011-S01, S04)
│       ├── autoresearch_proposer.rs # Starts the local model server, asks for one candidate, stops it before any gate (AH-I011-S02)
│       ├── layers.rs         # ETL conservation + UI/API surface + `uv run hkit-verify-{etl,ui,api}` dispatch (`verify/2`)
│       ├── contract.rs       # Contract I/O shell: git/file collection, RED worktree proof, commit-gate exception
│       ├── route.rs          # Gold Parquet loaders, quota cache (120s TTL), `opencode`/`pi` discovery (runtime-tagged), route
│       ├── curate.rs         # `curate --digest` curator digest (+ <= 1 KB Bots section)
│       ├── codeintel.rs      # `intel --refs/--impact/--rename`, v2 blake3 cache, route edges + git co-change
│       ├── ast.rs            # CLI-only tree-sitter facts (spans/imports/routes), 5 dialects, cached queries
│       ├── hints.rs          # Append-only PostToolUse hints (HKIT_HINTS, session caps, no source text)
│       ├── hints_locations.rs# Host-agnostic Claude/OpenCode/Pi location normalization
│       ├── queries/*.scm     # Pinned tree-sitter queries (rust/python/js/ts) loaded via include_str!
│       ├── tia.rs            # Test Impact Analysis (`pytest --testmon` / `vitest related` / deterministic fallback)
│       ├── bots.rs           # `curate --bots` / `--approve-bots`: SOUL.md anti-bloat, blake3 drift, Gold pi telemetry
│       ├── skills.rs         # Embedded `skills/*/SKILL.md` install/uninstall for `install-user`
│       ├── mutation.rs       # `verify --tier3`: diff-scoped `cargo-mutants`/`mutmut`, >= 80% on critical paths
│       ├── run.rs            # `hkit run start|end|worker-env`: runs, traces, verdicts
│       ├── run_llm.rs        # LLM call helper for `hkit run`
│       ├── run_wrap.rs       # `hkit run wrap` entry point
│       ├── ptop.rs           # Absorbed `ptop` binary parser (no `harness/ptop.py` wrapper)
│       ├── agent_shim.rs     # Agent runtime shim used by `hkit run wrap`
│       └── output.rs         # CLI output modes + `doctor`/`verify` result emitters
├── roles.json                # Role -> pool catalog (`orchestrator`, `implementer`, `reviewer`, `vision_judge`, `curator`)
├── skills/                   # 8 skills: 6 universal (`orchestrate`, `reflect`, `review`, `verify`, `release`, `hook-hints`) + `dream_loop`, `bootstrap_dream_loop`
├── packs/                    # Declarative Language Packs (<= 25 lines: `rust.json`, `python.json`, `typescript.json`)
├── adapters/                 # Host shims, installed via `hkit attach` or `hkit install-user`; gate policy stays in Rust
│   ├── antigravity_hooks.json  # JSON hook configs (<= 50 lines each)
│   ├── claude_settings.json
│   ├── codex_hooks.json
│   ├── agent_shim.ts         # TS lifecycle glue (<= 750L each)
│   ├── opencode_plugin.ts
│   └── pi_extension.ts
├── docs/
│   ├── adr/                  # ADR-H01..H13 (only high-reversal-cost decisions)
│   ├── apps/<app>/           # specs/ and tasks/ per app: agent, orchestrator, workshop, hkit, data-ml (SPEC-H79)
│   ├── architecture/         # ARQ-H01..H04 intent/architecture notes
│   ├── vision/               # V2 vision (with `docs/INTENT-V2.md`), open items, feature matrix
│   ├── status/               # ESTADO-ATUAL.md (current state)
│   └── reports/              # Verified findings and audits (dated `YYYY-MM-DD-*.md`)
├── schemas/                  # Draft 2020-12 JSON Schemas (additionalProperties: false)
│   ├── harness_config.schema.json
│   ├── evidence_receipt.schema.json
│   ├── mining_candidate.schema.json
│   ├── task_report.schema.json
│   ├── epic_report.schema.json
│   ├── verify_report.schema.json          # `verify/2` unified layer report
│   ├── visual_judge_verdict.schema.json   # L3 PASS|FAIL|SKIPPED_OFFLINE verdict
│   ├── worker_result.schema.json          # Worker hand-off contract (`worker_result/1`)
│   ├── validation_verdict.schema.json     # Gate 0/1/2 validator verdict (`validation_verdict/1`)
│   ├── judge_config.schema.json           # E1 opt-in judge/JEV cascade config (`judge_config/1`)
│   ├── pr_scorecard.schema.json           # E1 deterministic PR scorecard (`pr_scorecard/1`)
│   └── harness2_config.schema.json        # E3 `hkit-harness2` recursion config (`harness2_config/1`)
├── templates/                # Worker brief (10-line Design Gate) & Validator rubric
├── data-ml/                  # Multi-project Python + uv + DuckDB Medallion & deterministic verifiers
│   ├── pyproject.toml
│   ├── src/hkit_data/        # Deep Python modules (150..=750L each formatted)
│   │   ├── connectors.py     # Parameterized Bronze RO connectors (OpenCode, Claude, AGY, Pi, `hkit` receipts/history/hook_state)
│   │   ├── medallion.py      # Redaction, schemas, Bronze RO -> Silver -> Gold + manifest.json orchestration
│   │   ├── reporting.py      # Citation validation, shard export, Laya calibration, EpicReport scoring, CLI (`--repo-dir`)
│   │   ├── verify_common.py  # `verify/2` report build/validate/persist + scalar metric flattening
│   │   ├── verify_etl.py     # DuckDB schema/checksum/PK/anti-join/NULL diff, APFS sandbox, conservation, idempotency
│   │   ├── verify_ui.py      # Playwright trace.zip extractor, L0/L1 invariants, stdlib PNG L2 diff
│   │   ├── vision_judge.py   # L3 judge: `hkit route --pool vision_judge` + live `opencode run` (opt-in), fail-closed, SKIPPED_OFFLINE
│   │   ├── verify_api.py     # OpenAPI breaking diff + OTel span secret/N+1/p95 budgets
│   │   ├── verify_cli.py     # `--layer cli`: probe runner (help/JSON/ANSI/emoji/pty width/quit)
│   │   ├── dream.py          # `hkit-dream` plugin: dream-loop/orchestrate/bootstrap/mine/eval + `--contract-version`
│   │   ├── judge.py          # E1 Sans-IO PR scorecard: deterministic repo-only scoring (`hkit-judge`)
│   │   ├── judge_cascade.py  # E1 opt-in JEV-as-a-Judge -> System-2 fail-closed escalation (CLI boundary)
│   │   ├── surface.py        # E2 strict candidate surface: allowlist, path safety, tree helpers
│   │   ├── evidence.py       # E2 untruncated secret-redacted `context/` evidence workspace (data, never instructions)
│   │   ├── worktree_probe.py # E3 disposable detached-worktree Probe + tamper-lock verifier
│   │   ├── recursion.py      # E3 `hkit-harness2`: Propose -> Probe -> Compose offline optimizer
│   │   ├── library.py        # E4 project-scoped experience library with fail-closed evidence verification
│   │   └── calibrate.py      # E4 periodic calibration: `daily-mine` / `weekly-calibrate` / landing
│   └── tests/
│       ├── test_medallion.py # High-risk invariant tests (<= 750L formatted)
│       └── test_verify_*.py  # Real-fixture positive/negative verifier tests
├── intents/                  # Work queue: INTENT, SPEC and DRAFT per owner request; executor in `intents/EXECUTOR.md`
├── plugins/                  # Orca plugin `harness-observer` (TS sidebar panel and worker)
├── scripts/                  # Bun scripts for `mise` tasks and CI (`spec_status.ts`, `spec_check.ts`, `spec_judge.ts`, `pr_artifacts_check.ts`, `pr_artifacts.ts`, `review_render.ts`, `model_config.ts`, `judge_cascade.ts`, `exec_queue.ts`, `owner_notice.ts`, `spec_evidence.ts`, `mac_runner_job.ts`, `guardrails.ts`, `start_otelcol.ts`) and `agent.sh`
├── apps/
│   └── cavaco/               # Elixir Mix app `cavaco` (agent core, SPEC-H73/SPEC-R1); no dependency on hkit or Workshop
├── projects/                 # Vertical-slice projects (ADR-H08, ADR-H09)
│   └── orchestrator/         # Elixir Mix app `workshop` (ADR-H08): calls `hkit`/`hkit-redact` via CLI/JSON only; depends on `apps/cavaco` by path
└── .storage/                 # Gitignored derived artifacts (`receipts/`, `verify/runs/`, `verify-etl/`, `verify-ui/`, `jit_context.json`, `slop-baseline.json`, `hook_state.json`, `quota_cache.json`, `manifest.json`, Parquet, reports)
```

**Retired surfaces (E1–E4):** `harness/hooks/` and `harness/diagnose.py` are removed; the
`.storage/harness/improvements/active_candidate.json` pointer is gone. `hkit intel --jit`
no longer reads that pointer, `promote.apply_candidate` returns its payload in memory
without writing it, and `harness/self_improve.py` is single-shot (`--once`) with no
hourly daemon loop. The consolidated documentation entry point is `docs/INDEX.md`.

## 3. Dependency DAG (`Wave 8 + E1–E4`)

```mermaid
flowchart TD
    Bronze["External Bronze (READ-ONLY): alti, opencode.db, ~/.claude, ~/.gemini/antigravity-cli/brain, ~/.pi/agent/sessions, .storage"] --> DataML["data-ml/ (connectors + medallion + reporting)"]
    Schemas["schemas/*.schema.json"] --> DataML
    Schemas --> Core["crates/hkit-core (Sans-IO Rust)"]
    HarnessYAML[".harness/config.yaml + packs/*.json (legacy harness.yaml fallback)"] --> CLI["crates/hkit-cli (`hkit` on PATH)"]
    Core --> CLI
    CoreContract["hkit-core/src/contract.rs + comment.rs (pure contract / comment-slop gates)"] --> CLIContract["hkit-cli/src/contract.rs (git/file I/O, RED worktree, commit gate)"]
    CLIContract --> CLI
    Orca["orca account list --json"] --> CLI
    Bots["~/.orca/bots/*/SOUL.md (READ-ONLY)"] --> CLI
    Adapters["adapters/ (antigravity, claude, codex configs; opencode, pi glue)"] --> CLI
    CLI --> UserShims["Global User Shims (gated by .harness/config.yaml): ~/.gemini/config/hooks.json, ~/.config/opencode/plugins/, ~/.pi/agent/extensions/"]
    CLI --> Storage[".storage/receipts/ (latest+history), jit_context.json, hook_state.json, quota_cache.json, reports"]
    DataML --> Gold["Gold Parquet + manifest.json + laya_weights.json"]
    Gold --> CLI
    VerifyCLI["hkit-verify-etl / -ui / -api (`verify/2`)"] --> Runs[".storage/verify/runs/<run_id>.json"]
    CLI --> VerifyCLI
    CLI --> VerifyCli["hkit-verify-cli (`verify_cli.py`, dispatched by --layer cli)"]
    VerifyCli --> Runs
    DreamPlugin["hkit-dream (Python/uv): dream-loop / orchestrate / bootstrap / mine / eval + --contract-version"] --> CLI
    CLI --> DreamPlugin
    JudgeSchemas["judge_config / pr_scorecard.schema.json"] --> Judge["hkit-judge: `mise run judge` (repo-only scorecard + opt-in JEV/System-2 cascade)"]
    Judge --> Reports[".storage/reports/ judge + PR scorecard artifacts"]
    Harness2Schemas["harness2_config.schema.json"] --> Harness2["hkit-harness2: `uv run --project data-ml hkit-harness2` (Probe -> Compose)"]
    SurfaceEvidence["surface.py + evidence.py (E2 candidate surface + redacted context/)"] --> Harness2
    Library["library.py + calibrate.py (E4 experience library + periodic calibration)"] --> Harness2
    Harness2 --> Storage
    Workshop["projects/orchestrator/ (Elixir Mix app `workshop`, ADR-H08)"] --> CLI
    Workshop --> RedactCLI["hkit-redact (CLI/JSON redaction)"]
```

## 4. Boundary Rules
- **External Bronze Immutability:** on macOS `hkit-medallion run` re-executes itself under `sandbox-exec` with a write-deny profile over every Bronze root (`data-ml/src/hkit_data/bronze_jail.py`, ADR-H05); `data-ml/` opens SQLite with `?mode=ro` and reads `~/.claude`, `~/.gemini`, `~/.pi`, and `.storage` strictly read-only; `hkit-core` denies mutating Bronze paths and inline-interpreter commands (`exit 2` standard / exit `0` JSON `deny` for AGY); smoke tests run only on disposable detached worktrees outside `alti/grouper`. The PostToolUse context-budget advisory (SPEC-H14) reads the host-sent `transcript_path` with one read-only `File::open` (regular files only, at most the last 2 MiB), outside the ADR-H05 jail.
- **Sans-IO Purity:** `crates/hkit-core` forbids `unsafe`, `.unwrap()`, `.expect()`, `panic!`, and performs zero filesystem, network, or subprocess I/O.
- **Zero Crate Bloat & Mandatory Formatting:** Strictly 2 Rust crates (`hkit-core`, `hkit-cli`, each `.rs <= 750L` formatted under `cargo fmt`) and cohesive Python modules (`150..=750L` formatted under `ruff format`).
- **Bot Governance:** `hkit` never writes `~/.orca/bots/*`; drift is detected against `.storage/bots_baseline.json`, which only the owner refreshes with `hkit curate --approve-bots`.
- **Storage & User-Shim Isolation:** Attached host configs, `jit_context.json`, `slop-baseline.json`, `hook_state.json`, `quota_cache.json`, `latest.json`/`history.jsonl` receipts, `manifest.json`, Parquet datasets, and machine-generated `.storage/reports/` remain untracked in `.storage/`. User-global shims (`hkit install-user`) preserve non-`hkit` keys (e.g., `"orca-status"`) and no-op in `< 6ms` when `.harness/config.yaml` (and legacy `harness.yaml`) is absent.
- **Judge & Harness2 Boundaries:** `hkit-judge` scoring stays deterministic/repo-only; every network or System-2 side effect lives in `judge_cascade.py` and is opt-in. `hkit-harness2` validates `harness2_config.schema.json`, writes only derived state under `.storage/`, and keeps all outward effects injected. `library.py` admits entries only after `run_id`/`receipt_hash`/metric claims are verified; calibration is opt-in and offline by default.
- **No Active Pointer / No Daemon:** The retired `active_candidate.json` pointer is neither read by `hkit intel --jit` nor written by `promote.apply_candidate`; self-improvement is single-shot (`--once`) and never sleeps or installs a signal handler. Retired `harness/hooks/` and `harness/diagnose.py` must not be reintroduced.
