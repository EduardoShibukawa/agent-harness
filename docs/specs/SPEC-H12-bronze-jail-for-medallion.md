---
type: Spec
id: SPEC-H12
title: OS-Level Bronze Jail for the Medallion ETL
description: On macOS, `hkit-medallion run` re-executes itself under sandbox-exec with a generated profile that denies every write to Bronze, so invariant 1 holds for hkit's own reader by construction; other platforms run unjailed and say so.
rag_index: false
tags: [spec, bronze, data-ml, medallion, sandbox, security]
related:
  - docs/adr/ADR-H05-os-level-bronze-jail-for-hkit-readers.md
  - docs/specs/SPEC-H10-closed-bronze-shell-check.md
  - data-ml/src/hkit_data/medallion.py
updated: 2026-11-26T20:00:00Z
horizon: V1
adrs: [ADR-H05]
status: draft
acs:
  AC-1: "The profile built by `jail_profile` (section 3.2), applied with `/usr/bin/sandbox-exec -p`, makes a write to any jail root fail with PermissionError, while reads of files under the roots, a `mode=ro` SQLite read of a WAL database inside a root (with and without existing `-shm`/`-wal`), `git log` in a root, and writes under the output directory all succeed."
  AC-2: "On macOS, `hkit-medallion run` re-executes itself under sandbox-exec (section 3.3) and its `manifest.json` records `bronze_jail: sandbox-exec`; it exits 2 with an `HG-BRONZE-JAIL` message before ingesting anything when sandbox-exec is missing, a root or the output path cannot be quoted, the output directory lies inside a jail root outside a `.storage` directory, or the child has the jail marker but is not sandboxed."
  AC-3: "On a platform other than macOS the run proceeds unjailed, prints one `HG-BRONZE-JAIL unavailable` warning to stderr, and records `bronze_jail: unavailable`; an in-process `run_medallion` call records `bronze_jail: none`."
---

# SPEC-H12 — OS-Level Bronze Jail for the Medallion ETL

> **Baseline:** `main` @ `d70dc30`. **Horizon:** V1. **Decision:** ADR-H05 (scope chosen by the owner: hkit's own Bronze readers only; agents stay under the hook).

## 1. Principle

Invariant 1 says Bronze is strictly read-only. For agents the guarantee stays the SPEC-H10 hook. For hkit's own reader, the Medallion ETL, the OS can enforce it: the ETL never needs to write to Bronze, so a write-deny profile costs nothing and turns "the code is careful" into "the kernel refuses".

## 2. Problem

`hkit-medallion run` (also started by `hkit curate`, `crates/hkit-cli/src/curate.rs`) reads `opencode.db` (`connectors.py`, `mode=ro`), `~/.claude/projects`, the Antigravity brain and `~/.pi/agent/sessions` (`read_text`), and runs `git -C <repo> log` (`medallion.py`). Nothing but code review keeps a future change, a dependency or a bug from writing there.

Probed on this machine (macOS 27.2, Python sqlite 3.53.1) with a profile `(allow default)(deny file-write* (subpath <dir>))`: a `mode=ro` read of a WAL database works when `-shm`/`-wal` exist but fails ("unable to open database file") after a clean close, because the reader must create `-shm`; allowing just `<db>-shm` and `<db>-wal` fixes it; `immutable=1` opens but misses WAL frames ("no such table"), so it is not an option; `git log` works in a write-denied repo; `sandbox_check(getpid(), NULL, 0)` from `/usr/lib/libSystem.B.dylib` returns 0 outside and 1 inside a sandbox.

## 3. Target Behavior

### 3.1 Jail roots
A new module `data-ml/src/hkit_data/bronze_jail.py` (an OS boundary, so a new module is allowed) has `jail_roots(cfg: BronzeConfig) -> list[Path]`: the sorted, de-duplicated `os.path.realpath` of
- `cfg.claude_projects_dir`, `cfg.agy_brain_dir`, `cfg.pi_sessions_dir`, and `cfg.opencode_db_path.parent`;
- every absolute entry of `evidence.DEFAULT_PROTECTED_PATHS` and of `evidence._harness_protected_paths(cfg.alti_repo_dir)`;
- every relative entry of `evidence._harness_protected_paths(cfg.alti_repo_dir)`, joined to `cfg.alti_repo_dir` (alti's `data/`). The relative names in `DEFAULT_PROTECTED_PATHS` (`opencode.db`, `.claude/projects`, ...) are already covered by the first bullet.
Paths that do not exist are kept (a profile rule on a missing path is harmless and covers a path created later).

### 3.2 Profile
`jail_profile(roots: list[Path], sqlite_db: Path, out_dir: Path) -> str` is pure and returns, one rule per line:
```
(version 1)
(allow default)
(deny file-write* (subpath "<root>") ...)
(allow file-write* (literal "<realpath(sqlite_db)>-shm") (literal "<realpath(sqlite_db)>-wal"))
(allow file-write* (subpath "<realpath(out_dir)>"))
```
Later rules win in SBPL, so the two allows punch only those holes. It raises `ValueError` when any path contains `"`, `\` or a character below U+0020, and when `realpath(out_dir)` equals a root or lies inside one and none of its components is `.storage` (`hkit curate` writes `<repo>/.storage/medallion`, which stays allowed; `--out-dir ~/.claude/projects/x` does not).

### 3.3 Entering the jail
`enter_jail(cfg: BronzeConfig, argv: list[str]) -> str` returns the jail state, or never returns:
1. `sys.platform != "darwin"`: print `HG-BRONZE-JAIL unavailable: sandbox-exec is macOS-only; running unjailed` to stderr and return `"unavailable"`.
2. Environment `HKIT_BRONZE_JAIL == "1"` (this is the child): return `"sandbox-exec"` when `sandbox_check(os.getpid(), None, 0) != 0`, else exit 2.
3. Otherwise (the parent): exit 2 when `/usr/bin/sandbox-exec` is not a file or `jail_profile` raises; else `os.execve("/usr/bin/sandbox-exec", ["sandbox-exec", "-p", profile, sys.executable, "-m", "hkit_data.medallion", *argv], {**os.environ, "HKIT_BRONZE_JAIL": "1"})`.
Every exit 2 prints one stderr line starting with `HG-BRONZE-JAIL` and the reason, and happens before any ingestion. `sandbox_check` is called through `ctypes.CDLL("/usr/lib/libSystem.B.dylib")` with `restype = c_int`.

### 3.4 Wiring
- `BronzeConfig` (`medallion.py`) gains `bronze_jail: str = "none"`, and the run manifest gains `"bronze_jail": cfg.bronze_jail`.
- In `reporting.run_cli`, the `run` branch builds `cfg` as today, then calls `enter_jail(cfg, <the argv it parsed, sys.argv[1:] when None>)` and runs `run_medallion(dataclasses.replace(cfg, bronze_jail=state))`. No other subcommand changes.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `data-ml/src/hkit_data/bronze_jail.py` (new: 3.1-3.3), `data-ml/src/hkit_data/medallion.py` and `data-ml/src/hkit_data/reporting.py` (3.4, a few lines each), `data-ml/tests/test_bronze_jail.py` (new) | AC-1, AC-2, AC-3 | — | `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q` |
| **T02** | Coordinator: `docs/tasks/SPEC-H12/*`, this spec (`status: active`, log), ADR-H05, `docs/INDEX.md`, `ARCHITECTURE.md` (Bronze immutability line), `CLAUDE.md` (data-ml module list); run section 6 | — | T01 | `hkit verify --layer contract`, `mise run test-all`, section 6 |

## 5. Non-Goals

- Agents: no shims, no `chflags`, no OS user (ADR-H05). The hook stays their guard.
- Other platforms: no Landlock or bubblewrap yet; they run unjailed and say so.
- No change to what the ETL reads or how it redacts; other `hkit-*` CLIs do not read the session stores and are not jailed.

## 6. Verification (T02)

On this machine: `uv run --project data-ml hkit-medallion run --project-name h12check --out-dir <tmp>/.storage/medallion --hkit-storage .storage` exits 0, its `manifest.json` has `bronze_jail: sandbox-exec` and `conservation_ok: true`, and its `bronze_ingested` equals that of an in-process `run_medallion` with the same config (same reads, jailed or not). `--out-dir ~/.claude/projects/h12check` exits 2 with HG-BRONZE-JAIL and creates nothing. `hkit curate` still refreshes the medallion.

## 7. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
