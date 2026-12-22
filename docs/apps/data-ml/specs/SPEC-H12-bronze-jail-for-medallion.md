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
status: active
delivery: implemented-unverified
acs:
  AC-1: "The profile built by `jail_profile` (section 3.2), applied with `/usr/bin/sandbox-exec -p`, makes a write to any jail root fail with PermissionError, while reads of files under the roots, a `mode=ro` SQLite read of a WAL database inside a root (with and without existing `-shm`/`-wal`), `git log` in a root, and writes under the output directory all succeed."
  AC-2: "On macOS, `hkit-medallion run` re-executes itself under sandbox-exec (section 3.3) and its `manifest.json` records `bronze_jail: sandbox-exec`; it exits 2 with an `HG-BRONZE-JAIL` message before ingesting anything when sandbox-exec is missing, the profile cannot be built (unquotable path, no roots, an output directory that equals, contains or lies inside a root, a relative protected entry escaping the repo), the parent is already sandboxed, the re-exec fails, or the child's marker is not the profile digest or the child is not sandboxed."
  AC-3: "On a platform other than macOS the run proceeds unjailed, prints one `HG-BRONZE-JAIL unavailable` warning to stderr, and records `bronze_jail: unavailable`; an in-process `run_medallion` call records `bronze_jail: none`."
---

# SPEC-H12 — OS-Level Bronze Jail for the Medallion ETL

> **Baseline:** `main` @ `5350fad` (SPEC-H11 merged). **Horizon:** V1. **Decision:** ADR-H05 (scope chosen by the owner: hkit's own Bronze readers only; agents stay under the hook). **Reviews (Gemini):** r1 `ctx_4e393a4e481e` FAIL 4 P0 / 4 P1 / 2 P2 (report `.storage/handoff/spec-h12-review-r1.md`: an output directory above a root re-allows it, the `.storage` carve-out, the marker trusting any outer sandbox and nested sandbox-exec exiting 71, symlinked database paths, untestable hard-coded boundaries, missing repo roots), applied in r2; r2 `ctx_8608dffb3435` FAIL 1 P0 / 1 P1 / 1 P2 (report `.storage/handoff/spec-h12-review-r2.md`: all r1 findings closed, 3.1-3.3 judged sound; an existing in-process `run_cli` test, `platform="darwin"` in two test calls, lazy `CDLL`, three phrasings), applied in r3, which goes to execution without another round (narrow findings, memory `spec-review-loop-cap`).

## 1. Principle

Invariant 1 says Bronze is strictly read-only. For agents the guarantee stays the SPEC-H10 hook. For hkit's own reader, the Medallion ETL, the OS can enforce it: the ETL never needs to write to Bronze, so a write-deny profile costs nothing and turns "the code is careful" into "the kernel refuses".

## 2. Problem

`hkit-medallion run` (also started by `hkit curate`, `crates/hkit-cli/src/curate.rs`) reads `opencode.db` (`connectors.py`, `mode=ro`), `~/.claude/projects`, the Antigravity brain and `~/.pi/agent/sessions` (`read_text`), and runs `git -C <repo> log` (`medallion.py`). Nothing but code review keeps a future change, a dependency or a bug from writing there.

Probed on this machine (macOS 27.2, Python sqlite 3.53.1) with a profile `(allow default)(deny file-write* (subpath <dir>))`: a `mode=ro` read of a WAL database works when `-shm`/`-wal` exist but fails ("unable to open database file") after a clean close, because the reader must create `-shm`; allowing just `<db>-shm` and `<db>-wal` fixes it; `immutable=1` opens but misses WAL frames ("no such table"), so it is not an option; `git log` works in a write-denied repo; `sandbox_check(getpid(), NULL, 0)` from `/usr/lib/libSystem.B.dylib` returns 0 outside and 1 inside a sandbox.

## 3. Target Behavior

### 3.1 Jail roots
A new module `data-ml/src/hkit_data/bronze_jail.py` (an OS boundary, so a new module is allowed) has `jail_roots(cfg: BronzeConfig) -> list[Path]`: the sorted, de-duplicated `Path(os.path.realpath(p))` of
- `cfg.claude_projects_dir`, `cfg.agy_brain_dir`, `cfg.pi_sessions_dir`;
- both `cfg.opencode_db_path.parent` and `Path(os.path.realpath(cfg.opencode_db_path)).parent` (a symlinked database keeps its real directory jailed);
- the repo inputs the ETL reads: `cfg.feedback_ledger_path` (the file itself), `cfg.governance_dir`, and `cfg.alti_repo_dir / ".git"`; when that `.git` is a file whose stripped content starts with `gitdir:` (any other `.git` file adds nothing more), also `X` (the stripped rest of that line) (resolved against `cfg.alti_repo_dir` when relative) and, when `X/commondir` exists, the directory it names (resolved against `X`);
- every absolute entry of `evidence.DEFAULT_PROTECTED_PATHS` and of `evidence._harness_protected_paths(cfg.alti_repo_dir)`;
- every relative entry of `evidence._harness_protected_paths(cfg.alti_repo_dir)`, joined to `cfg.alti_repo_dir` (alti's `data/`); an entry whose `os.path.normpath` is `.` or whose first path component is `..` raises `ValueError` (`..foo` is a valid name). The relative names in `DEFAULT_PROTECTED_PATHS` (`opencode.db`, `.claude/projects`, ...) are covered by the first two bullets.
Paths that do not exist are kept (a rule on a missing path is harmless and covers a path created later).

### 3.2 Profile
`jail_profile(roots: list[Path], sqlite_db: Path, out_dir: Path) -> str` is pure and returns, one rule per line:
```
(version 1)
(allow default)
(deny file-write* (subpath "<root>") ...)
(allow file-write* (literal "<realpath(sqlite_db)>-shm") (literal "<realpath(sqlite_db)>-wal"))
(allow file-write* (subpath "<realpath(out_dir)>"))
```
Later rules win in SBPL, so the two allows punch only those holes. It raises `ValueError` when `roots` is empty (a bare `(deny file-write*)` denies the whole disk), when any path contains `"`, `\` or a character below U+0020, and when `realpath(out_dir)` equals a root, lies inside a root, or contains a root (an allow on an ancestor would re-allow every root under it). There is no `.storage` exception: `hkit curate` on a repo that is itself a protected path fails closed, and the default output directory (`agent-harness/.storage/medallion`) overlaps no root. `out_dir` is the directory the run writes, `medallion._project_output_dir(cfg.output_dir, cfg.project_name)`, not `cfg.output_dir`.

### 3.3 Entering the jail
`enter_jail(cfg: BronzeConfig, argv: list[str], *, sandbox_exec: Path = Path("/usr/bin/sandbox-exec"), platform: str = sys.platform, environ: Mapping[str, str] = os.environ) -> str` returns the jail state, or never returns. The keyword arguments are the OS boundary, so tests pass real values instead of patching:
1. `platform != "darwin"`: print `HG-BRONZE-JAIL unavailable: sandbox-exec is macOS-only; running unjailed` to stderr and return `"unavailable"`.
2. Build `profile = jail_profile(jail_roots(cfg), cfg.opencode_db_path, <out_dir of 3.2>)`; a `ValueError` exits 2. The **marker** is `sha256(profile)` in hex.
3. `"HKIT_BRONZE_JAIL" in environ`, even with an empty value (this is the child): return `"sandbox-exec"` when it equals the marker and `sandbox_check(os.getpid(), None, 0) != 0`; otherwise exit 2 (a stale or foreign marker, or no sandbox).
4. Otherwise (the parent): exit 2 when `sandbox_exec` is not a file, or when `sandbox_check(os.getpid(), None, 0) != 0` (already inside some sandbox, where a nested `sandbox-exec` fails with exit 71); else `os.execve(sandbox_exec, ["sandbox-exec", "-p", profile, sys.executable, "-m", "hkit_data.medallion", *argv], {**environ, "HKIT_BRONZE_JAIL": marker})`, and an `OSError` from it exits 2.
Every exit 2 prints one stderr line starting with `HG-BRONZE-JAIL` and the reason, then raises `SystemExit(2)`, before any ingestion. `sandbox_check` is called through `ctypes.CDLL("/usr/lib/libSystem.B.dylib")` with `restype = c_int`, loaded lazily inside that helper (never at import time, so the module imports on Linux).

### 3.4 Wiring
- `BronzeConfig` (`medallion.py`) gains `bronze_jail: str = "none"`, and the run manifest gains `"bronze_jail": cfg.bronze_jail`.
- In `reporting.run_cli`, the `run` branch builds `cfg` as today, then calls `enter_jail(cfg, <the argv it parsed, sys.argv[1:] when None>)` and runs `run_medallion(dataclasses.replace(cfg, bronze_jail=state))`. No other subcommand changes. On macOS `enter_jail` replaces the process, so tests drive `run_cli(["run", ...])` only through `subprocess.run`; in-process tests call `run_medallion(cfg)` or the pure functions.

### 3.5 Tests (T01)
Use real processes and temp directories, never the real Bronze: every subprocess run of `python -m hkit_data.medallion run` gets `env={**os.environ, "HOME": str(tmp_path)}` (minus any `HKIT_BRONZE_JAIL`) plus `--repo-dir`, `--out-dir` and `--hkit-storage` under `tmp_path`, so the default session stores resolve under `tmp_path`. The `sandbox-exec` tests carry `pytest.mark.skipif(sys.platform != "darwin", reason="sandbox-exec is macOS-only")` (coordinator-approved for this OS boundary). The AC-3 case calls `enter_jail(..., platform="linux")`; the missing-binary case passes `platform="darwin", sandbox_exec=tmp_path / "missing", environ={}`, and the foreign-marker case passes `platform="darwin", environ={"HKIT_BRONZE_JAIL": "x"}` (both exit 2 before `sandbox_check`, so they run on any OS). The existing `data-ml/tests/test_wave7.py::test_cli_run_project_name_isolates` calls `run_cli(["run", ...])` in-process and reads the real `$HOME`; T01 changes it to `subprocess.run([sys.executable, "-m", "hkit_data.medallion", "run", ...], env=<as above>)` with its assertions unchanged.

## 4. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `data-ml/src/hkit_data/bronze_jail.py` (new: 3.1-3.3), `data-ml/src/hkit_data/medallion.py` and `data-ml/src/hkit_data/reporting.py` (3.4, a few lines each), `data-ml/tests/test_bronze_jail.py` (new, per 3.5), `data-ml/tests/test_wave7.py` (one test moves to a subprocess, 3.5) | AC-1, AC-2, AC-3 | — | `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q` |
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
| 1 | T01 (+ one review fix: AC citations) | `opencode/hy4-flash-free` |
| 2 | T02 (coordinator) | — |

Spec reviews before execution: two Gemini `gemini-4-hydrogen` rounds. r1 found structural profile and marker holes, so 3.1-3.3 were rewritten; r2 judged 3.1-3.3 sound and found narrow test-scope issues, applied in r3, which went to execution without another round.

Issues found during execution:

- T01 review: the coordinator read `bronze_jail.py` against 3.1-3.3 (no deviation) and found the new tests carried no `SPEC-H12:AC-n` citations, which the contract layer reads; fixed in a second worker commit. On macOS the jail tests run (none skipped): `test_bronze_jail.py` + `test_wave7.py` 13 passed; data-ml 338 passed (was 331).
- Section 6 on this machine, against the real Bronze (reads only): the jailed `hkit-medallion run --project-name h12check` exited 0 with `bronze_jail: sandbox-exec`, `bronze_ingested` 2250, 2249 silver + 1 quarantine, `conservation_ok: true`; an in-process `run_medallion` with the same config gave the same counts with `bronze_jail: none`; `--out-dir ~/.claude/projects/<x>` exited 2 with `HG-BRONZE-JAIL: output directory overlaps jail root` and created nothing; `hkit curate --digest` reported `medallion: refreshed` and its manifest records `bronze_jail: sandbox-exec`.
