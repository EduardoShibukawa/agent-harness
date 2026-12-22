# agent-harness (`hkit`)

A Sans-IO Rust core plus a thin CLI for agent-harness delegation: fail-closed
verification, hook telemetry, routing/intelligence, Medallion ETL, and idempotent
`mise`/host-adapter integration. See `ARCHITECTURE.md` and `CONVENTIONS.md` for
the dependency DAG and invariants. See [docs/status/ESTADO-ATUAL.md](docs/status/ESTADO-ATUAL.md)
for the current state, diagrams and pending work.

## Layout

- `crates/hkit-core/` — 100% Sans-IO core (`config`, `hooks`, `intel`, `quota`, `route`, `verify`, `otel`, `mise`).
- `crates/hkit-cli/` — thin synchronous CLI (`hkit` binary).
- `data-ml/` — Medallion ETL + Python verifiers (`hkit-data` package, `hkit-medallion`).
- `adapters/` — host shims (Claude / OpenCode / Pi / Antigravity / Codex): JSON hook configs plus TypeScript glue run with `bun`.
- `.harness/config.yaml` + `.harness/<app>/config.yaml` + `packs/` — monorepo portability contract and language packs (`harness.yaml` remains a legacy fallback).
- `projects/orchestrator/` — Elixir `workshop` runtime, agent and ADLC orchestration.
- `apps/cavaco/` — Elixir `cavaco` agent core (SPEC-H73/SPEC-R1); the orchestrator depends on it by path.
- `docs/apps/<app>/{specs,tasks}/` — specs and tasks per app (SPEC-H79); `docs/INDEX.md` is the entry point.

JS/TS tooling runs exclusively on **bun** (pinned in `mise.toml`). Repo scripts are
bun/TypeScript (`scripts/*.ts`); the only shell scripts are the installer
`install.sh` and `scripts/agent.sh`. Some `mise` tasks still chain shell steps
(`cd data-ml && ...`, `mkdir -p`, `cp`).

## Quick start

```bash
curl -LsSf https://raw.githubusercontent.com/EduardoShibukawa/agent-harness/main/install.sh | sh
hkit doctor --repo .
hkit attach .
```

Or build from source:

```bash
git clone https://github.com/EduardoShibukawa/agent-harness.git
cd agent-harness
./install.sh
```

## Prerequisites

`mise` installs the pinned toolchain (`python`, `uv`, `bun`) from `mise.toml`.
From the repo root:

```bash
mise install
```

## Common commands

All commands below are run from the repo root.

```bash
mise run test-all        # Rust + Python + data-ml + catalog + adapter suites
mise run ci-gate         # eval pipeline + PASS/FAIL gate
```

## hkit CLI

Build once with `cargo build --workspace` (or use the installed `hkit` from
`hkit install-user`). All commands accept `--repo <path>` where noted.

```bash
hkit doctor --repo .                         # environment sanity check
hkit attach <REPO_PATH>                      # install host adapters + .storage/
hkit mise sync --repo .                      # idempotently sync hkit tasks into mise.toml
hkit install-user                            # install the hkit binary and global shims
  # Cold-start path: ~/.local/bin/hkit — usable from any repo, no checkout
  # assumptions needed
hkit verify --diff --ratchet --layer all --repo .   # fail-closed verification
hkit intel --diff --jit --repo .             # changed-file intelligence
hkit hook stop --repo .                      # stop hook (continuation / telemetry check)
```

`hkit attach`, `hkit init`, and `hkit mise sync` preserve existing `[tools]`,
`[env]`, and non-`hkit` `[tasks.*]` in `mise.toml`. The managed tasks are
`hkit:doctor`, `hkit:verify`, `hkit:intel`, and `hkit:stop`; re-running sync is a
no-op once they are current.

## Dream lab (`hkit-dream` plugin)

The Dream Loop lab commands are **not** built into the Rust `hkit` binary; they
are dispatched to the `hkit-dream` Python plugin (installed from `data-ml/`):

```bash
hkit dream bootstrap --name <slug> --level 2 --fs-globs "src/**" --repo .
hkit dream orchestrate --bot .hkit/bots/<slug> --repo .
hkit dream mine --bot <slug> --repo .
hkit dream eval --eval .hkit/bots/<slug>/answer-key.md --bot <slug> --repo .
hkit dream dream-loop status|quality|architect-report|cost|trace --bot <slug> --repo .
```

`hkit doctor` probes `hkit-dream --contract-version` and reports the resolved
source (`sibling` / `path` / `data_ml_dir`) plus compatibility with the Rust
core contract. A missing `hkit-dream` is reported as absent and never fails
`doctor`; only a present plugin with a mismatched major version emits a warning.

## Runs

```bash
hkit run start --agent <AGENT> --worktree <WORKTREE> --model <MODEL> [--spec <SPEC>] [--output <DIR>]
hkit run end --run-id <RUN_ID> [--runs-root .storage/harness/runs]
```

`run start` agents: `opencode`, `pi`, `dsh`, `centai`, `ornith`, `qwen`.
`run end` gathers the trace, resource profile, and verdict (use
`--receipt-repo`, `--worker-run`, `--ptop-seconds 0` as needed — see
`hkit run end --help`).

## Medallion ETL

```bash
cd data-ml && uv run hkit-medallion run          # run the medallion pipeline
cd data-ml && uv run hkit-medallion module-health # report module health
cd data-ml && uv run pytest -q                  # ETL/verifier tests
```

`hkit-medallion` subcommands: `run`, `export-shards`, `laya-calibrate`,
`module-health`, `routing-outcomes`, `validate-candidates`, `reduce`, `score-epic`.

## Invariants

- Bronze sources are strictly READ-ONLY.
- No secret/PII leakage: redaction in Silver/Gold/Quarantine and secret-leak blocks.
- Design Gate before edits; subtraction-first (strictly 2 Rust crates, file-line budgets in `.harness/config.yaml`).
- Fail-closed verification: invalid config, format drift, tampered receipts, or stale trees exit non-zero.
- Derived state lives in `.storage/` and is never committed.
