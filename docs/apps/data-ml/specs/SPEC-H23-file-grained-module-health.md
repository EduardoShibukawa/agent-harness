---
type: Spec
id: SPEC-H23
title: File-Grained Gold Module Health
description: "Make the Gold `module_health` table key on repository files instead of session groupings: each fix/revert commit's Silver `git_commit` pain is attributed to the files that commit touched (the same `git log --name-only` the co-change table already parses), so `module_health_top.json` and the curate/route hotspots name real files."
rag_index: false
tags: [spec, medallion, gold, module-health, hotspots, curate, dogfood]
related:
  - docs/specs/SPEC-H20-curate-project-scope-and-file-hotspots.md
  - data-ml/src/hkit_data/reporting.py
  - data-ml/src/hkit_data/medallion.py
  - crates/hkit-cli/src/curate.rs
updated: 2026-11-27T18:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`build_module_health(silver, out_dir, repo_dir)` writes one row per (`module_key`, `source_type`) where `module_key` is a path tracked at `HEAD` of `repo_dir` (`git ls-files`) touched by a fix/revert commit whose Silver `git_commit` row is `git:<sha[:12]>`; `record_count` is the number of such commits touching the file and the sums/`token_tax_index` use the existing formulas over those commits. Rows from session sources (`opencode_session`, `claude_session`, `agy_session`, `pi_session`, `hkit_receipt`), files deleted at `HEAD`, and commits touching more than 25 files contribute no row. A `repo_dir` without `.git` yields an empty table with the same columns."
  AC-2: "After `run_medallion` on a config whose `alti_repo_dir` is a git repository with fix commits, every `module` in `gold/module_health_top.json` is a path printed by `git ls-files` in that repository, and the file validates against `schemas/gold_projections.schema.json` (unchanged)."
---

# SPEC-H23 — File-Grained Gold Module Health

> **Baseline:** `main` @ `15c8a84`. **Horizon:** V2 (the Gold `module_health` of `VISION_AND_MVP.md`). **Source:** owner chose idea (a) of the post-H22 handoff ("Gold `module_key` groups by session/worktree, not by file"), 2026-11-27; deferred by SPEC-H20 section 4 ("making `module_health` per file is a design change for its own spec"). **Review (Gemini):** r1 `ctx_f7b06094ad4b` WARN, 0 P0, 1 P1 (`git log` C-quotes non-ASCII paths, `git ls-files -z` does not: add `-c core.quotePath=false`), 4 P2 (dedupe `(record_id, file)` against 12-hex collisions; merge commits list 0 files, kept so to avoid double-counting; RED must run the whole test file and AC-2 names all six missing sources; the fallback note is about `curate --digest`); report `.storage/handoff/spec-h23-review-r1.md`, all applied. Its simulation of T01 on a copy passed (359 data-ml tests, ruff, co-change byte-identical, `reporting.py` 739 lines, cargo curate/route). No r2 (memory `spec-review-loop-cap`).

## 1. Problem

`reporting.py` `_MH_SQL` keys `module_health` on a session grouping: `feedback_ledger` `module=`, an OpenCode `dir=` (a worktree path), a `governance_doc` record id, else `<source_type>:<agent>`. Measured on this worktree after the H22 digest: `module_health_top.json` has 50 rows, **0 of them files** (`agy_session:antigravity` 9646, `pi_session:pi` 3848, `/Users/shibuka/orca/agent-harness` 2276, `claude_session:claude`, `git_commit:git`, worktree paths ...). Since SPEC-H20, `curate.rs` `load_module_health_hotspots` drops every non-file row, so the Gold hotspot list is always empty and `hkit curate --digest` / `hkit route` fall back to `file_line_hotspots` (the 5 largest files, `pain_score: 0`). The pain signal never reaches a file. `feedback_ledger` and `governance_doc` rows no longer exist in agent-harness Silver (SPEC-H22).

The only Silver source with a deterministic file link is `git_commit` (fix/revert commits, `record_id = git:<sha[:12]>`, `medallion.py:384`); `build_co_change_pairs` already runs `git log --grep=^(fix|revert) -i -E --name-only --format=COMMIT:%H` on the same `repo_dir`. Probe on this repo (195 commit-file pairs, 190 tracked at HEAD): top files `adapters/opencode_plugin.ts` (10 fixes, index 130), `crates/hkit-cli/src/hook.rs` (8, 104, 749 lines), `crates/hkit-cli/src/main.rs` (8), `crates/hkit-cli/src/hook_state.rs` (7, 91, 738 lines).

## 2. Target Behavior

### 2.1 One git parser for both tables (`reporting.py`)

- Add `_fix_commit_files(repo_dir: Path) -> list[tuple[str, set[str]]]`: if `(repo_dir / ".git").exists()`, run the `git log` of `build_co_change_pairs` today with `-c core.quotePath=false` added right after `-C <repo_dir>` (so a non-ASCII path is printed verbatim, as `git ls-files -z` prints it; ASCII output is unchanged), and return `(full_sha, files)` per commit in log order (the `COMMIT:` line gives the sha; blank lines skipped); a non-zero exit or no `.git` returns `[]`. No `-m` / `--first-parent`: a merge commit whose message matches lists 0 files and contributes nothing, which avoids double-counting the branch fix commit it merges.
- `build_co_change_pairs` calls it and feeds each file set to `_count_co_change_pairs` (unchanged, still skips sets over 25). Output must be byte-identical to today (the existing `test_routing_outcomes_and_co_change_pairs_invariants` stays green unchanged).

### 2.2 File-keyed `module_health`

- Signature: `build_module_health(silver_parquet: Path, output_dir: Path = DEFAULT_OUTPUT_DIR, repo_dir: Path = DEFAULT_CORPUS_ROOT)`.
- Tracked set: `git -C <repo_dir> ls-files -z` split on `\0` (empty set without `.git` or on a non-zero exit).
- In the DuckDB connection, create `commit_files (record_id VARCHAR, file VARCHAR)` and insert `("git:" + sha[:12], f)` for every commit from `_fix_commit_files` with `len(files) <= 25` and every `f` in the tracked set (the bound matches co-change: sweeping commits carry no per-file signal). Insert each `(record_id, file)` pair once (skip duplicates, e.g. two commits colliding on a 12-hex prefix), so the join can never fan out; the 12-hex `record_id` stays the join key because that is what Silver stores.
- Rewrite `_MH_SQL`: `tagged` = Silver rows `JOIN commit_files cf ON s.record_id = cf.record_id AND s.source_type = 'git_commit'`, with `cf.file AS module_key`; the outer `SELECT ... GROUP BY module_key, source_type ORDER BY token_tax_index DESC, module_key ASC, source_type ASC` and every output column, type and formula stay as they are. Drop the `CASE` and its session/ledger/governance branches. Keep `{0}` as the Silver path placeholder.
- An empty `commit_files` still writes `gold/module_health.parquet` with the same columns (0 rows).
- `medallion.py` `run_medallion`: `build_module_health(silver_path, out_dir, cfg.alti_repo_dir)`. The `module-health` subcommand of `reporting.py` main gets `--repo-dir` (default `str(DEFAULT_CORPUS_ROOT)`, like `routing-outcomes`) and passes it.
- No change to `_write_gold_json_projections` (it already selects `module_key, token_tax_index, total_rework, total_errors + total_thrash`), to `schemas/gold_projections.schema.json`, or to the Rust crates: `load_module_health_hotspots` already keeps only existing in-repo source files.

### 2.3 Tests

- New `data-ml/tests/test_file_module_health.py` (tmp dirs only; never Bronze): a helper builds a tmp git repo (`git -c user.email=... -c user.name=...` as in `test_medallion.py:174-195`) with `feat: init` adding `a.py`, `b.py`, `gone.py`; `fix: a` editing `a.py`; `fix: a and b` editing both; `fix: gone` editing `gone.py`; `chore: drop gone` deleting `gone.py`; `fix: sweep` adding 26 new files `s00.py..s25.py`.
  - `# SPEC-H23:AC-1`: a Silver Parquet written with DuckDB holding one `git_commit` row per fix commit (`record_id = "git:" + sha[:12]`, `pain_score` 9, `rework_count` 1, other counts 0, all `SilverRecord` columns) plus one `opencode_session` row `dir=/x/wt` with `pain_score` 50; `build_module_health(silver, tmp_out, repo)` -> `module_key` set is exactly `{"a.py", "b.py"}`, `a.py` has `record_count` 2 and `total_rework` 2, `b.py` 1; no `/x/wt`, `gone.py` or `s*.py` key. A second call with `repo_dir` = a dir without `.git` -> the Parquet exists with 0 rows.
  - RED: run the whole `tests/test_file_module_health.py` on the unmodified code (AC-1 alone fails with `TypeError`, which is not a pack RED marker; AC-2 fails with `AssertionError`, which is).
  - `# SPEC-H23:AC-2`: `run_medallion` with a `BronzeConfig` (field list as `test_wave7.py:76-88`) whose six non-git sources (`feedback_ledger_path`, `governance_dir`, `opencode_db_path`, `claude_projects_dir`, `agy_brain_dir`, `pi_sessions_dir`) are all missing paths under `tmp_path`, `hkit_storage_dir=None`, and `alti_repo_dir` = the repo -> `gold/module_health_top.json` has rows, each `module` is in `git ls-files` of the repo, and it validates against `schemas/gold_projections.schema.json`.
- Delete `test_module_health_key_distinguishes_worktrees` from `data-ml/tests/test_deny_and_module_health.py` (it tests a `dir=` regex literal that `_MH_SQL` no longer uses) and the module docstring's "module-health keying" wording; drop the `duckdb` import if unused.
- `data-ml/tests/test_medallion.py` `test_medallion_idempotency_2x`: its fixture has no git repo, so the file-keyed table is empty; change `assert m1 == m2 and m1[0] > 0` to `assert m1 == m2` (the row assertion lives in AC-1). No other line of that file changes.

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `data-ml/src/hkit_data/reporting.py` (2.1, 2.2), `data-ml/src/hkit_data/medallion.py` (one call), `data-ml/tests/test_file_module_health.py` (new), `data-ml/tests/test_deny_and_module_health.py`, `data-ml/tests/test_medallion.py` (one assertion) | AC-1, AC-2 | — | `cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q`; every touched file <= 750 lines formatted |
| **T02** | Coordinator: `docs/tasks/SPEC-H23/*`, this spec (`status: active`, log), `docs/INDEX.md`; section 5 | — | T01 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

## 4. Non-Goals

- No attribution of session pain (`opencode_session`, `claude_session`, `agy_session`, `pi_session`, `hkit_receipt`) to files by parsing paths out of transcripts: noisy and not deterministic; a later spec if Gold needs it.
- No session-grain health table: routing quality per model/agent already lives in `routing_outcomes`.
- No Rust change: `hkit curate --digest` (`curate.rs:261-265`) keeps preferring Gold hotspots and falls back to `file_line_hotspots` only when Gold is empty, so a large file with no fix history does not appear in the digest when Gold has rows (the size budget stays enforced by `hkit verify --ratchet`); bare `hkit curate` (`route.rs:313-314`) always appends the file-line hotspots and is unaffected.
- No change to the hotspot thresholds (`escalate >= 100`, `watch >= 40`), the projection limit (50) or the schema.
- No edit of the stale local `.storage/slop-baseline.json` (handoff idea c, owner decision).

## 5. Verification (T02)

(1) Before/after `hkit curate --digest --repo .`: `module_health_top.json` rows that are files (0 of 50 before) and the top 5; `.storage/curator_hotspots.json` entries with `pain_score > 0` (0 before); (2) `## Hotspots` of `.storage/reports/curator_digest_latest.md` lists files from Gold; (3) `mise run test-all`, `mise run ci-gate` pass; (4) `hkit doctor --repo .` `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `opencode/hy4-flash-free` (`cent-ai/deepseek-v4.1-flash-free` first: daily free pool used up, stopped before any edit) |
| 2 | T02 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_ce96a483fb17`, `5287ecb`): as specified; `_fix_commit_files` and `_tracked_files` shared helpers, `commit_files` deduplicated, `_MH_SQL` is a join; RED `E       assert False` (AC-2, whole file); `cd data-ml && uv run pytest -q` 359 passed; `reporting.py` 739 lines; cargo curate/route 7 + 3 passed. Diff review found nothing to fix.
- T02: Section 5: (1) after `hkit curate --digest --repo .` (repo-local `data-ml`, so the new code), `module_health_top.json` rows that are files 0 -> 50 of 50; top 5 `adapters/opencode_plugin.ts` (index 130, 10 fixes), `adapters/opencode_plugin.test.ts` (104), `crates/hkit-cli/src/hook.rs` (104), `crates/hkit-cli/src/main.rs` (104), `crates/hkit-cli/src/hook_state.rs` (91); `.storage/curator_hotspots.json` entries with `pain_score > 0` 0 -> 5 of 5; (2) the digest `## Hotspots` now lists those five Gold files (four `deny` HG-CURATE-HOTSPOT, `hook_state.rs` `allow`) instead of the five largest files; (3) `mise run test-all` exit 0 (`test-harness` 58, cargo 216 + 4 + 3 + 184, data-ml 359) and `mise run ci-gate` exit 0; (4) `hkit doctor --repo .` `ok`; `hkit verify --layer contract` PASS. Note: a repo without its own `data-ml/` (alti) runs the medallion from the compile-time checkout, so it gets file-grained Gold once `main` (`/Users/shibuka/orca/agent-harness`) has this change.
