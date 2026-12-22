---
type: Spec
id: SPEC-H20
title: Curate Project Scope and File Hotspots (post-H19 alti Dogfood)
description: "`hkit curate --digest` refreshes the medallion with `--project-filter <project_name>` so each project's Gold is mined from its own sessions (agent-harness Gold held 46 alti worktrees and 0 agent-harness modules); curate hotspots keep only Gold rows that name a source file inside the repo; the hotspot line ceiling is the project's `slop_budget.max_file_lines` instead of a fixed 800."
rag_index: false
tags: [spec, curate, medallion, gold, hotspots, slop-budget, dogfood]
related:
  - docs/specs/SPEC-H18-alti-dogfood-findings.md
  - crates/hkit-cli/src/curate.rs
  - crates/hkit-cli/src/route.rs
  - crates/hkit-core/src/route.rs
  - data-ml/src/hkit_data/reporting.py
  - data-ml/src/hkit_data/connectors.py
updated: 2026-11-27T05:40:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "The medallion command that `hkit curate --digest` runs passes `--project-filter <project_name>` next to `--project-name <project_name>` (same value), for any non-empty `project_name`; an empty `project_name` still skips the refresh."
  AC-2: "Curate hotspots built from Gold `module_health_top.json` keep only rows whose `module` has an extension `collect_repo_source_files` scans (`rs`, `py`, `ts`, `tsx`, `js`, `jsx`, `html`) and resolves to an existing regular file inside the canonical repo; rows such as `agy_session:antigravity`, `git_commit:git`, an absolute path of another worktree, `../x.py` outside the repo, `docs/a.md`, or a directory named `x.py` are dropped. When no row is kept, `hkit curate --digest` lists the file-line hotspots, as it does today for an empty Gold."
  AC-3: "`evaluate_curation_hotspot` denies on lines when `file_lines > max_file_lines`, where `max_file_lines` is the project's `harness.yaml` `slop_budget.max_file_lines`, read by `hkit curate` and `hkit curate --digest`; 750 (the `SlopBudget` default) with no `harness.yaml`, an invalid or unreadable one (curate stays best-effort and advisory), or no `slop_budget`. The pain (>= 100) and rework (>= 10) rules do not change. With a valid `harness.yaml` declaring `max_file_lines: 2000`, a 1891-line source file is `HG-CURATE-OK` in `.storage/curator_hotspots.json`; with no `harness.yaml`, a 751-line file is `HG-CURATE-HOTSPOT`."
---

# SPEC-H20 — Curate Project Scope and File Hotspots (post-H19 alti Dogfood)

> **Baseline:** `main` @ `6f876ed` (SPEC-H17..H19 merged). **Horizon:** V2 (self-improvement loop inputs). **Review (Gemini):** r1 `ctx_9af631b30b53` FAIL, 1 P0 (the AC-3 fixture needs `version: 1` + `project_name` and must go through the `harness.yaml` load path, with no `uv`), 3 P1 (`canonical_repo` + `is_file` in the keep rule, the existing digest test spawns `uv` against real Bronze, project-filter caveats and downstream Gold effects), 3 P2 (invalid `harness.yaml` behaviour, one re-export pattern plus unused-import cleanup, extension set aligned with `collect_repo_source_files`); report `.storage/handoff/spec-h20-review-r1.md`, all applied. All narrow, so execution starts without an r2 (memory `spec-review-loop-cap`). **Source:** owner chose "nova rodada de dogfood no alti" (2026-11-27), then "Sim" to fixing the hkit findings. Dogfood worktree `alti/dogfood-h12` @ `3ec7285` (same tree as alti `main` @ `a27fd30`; reused, nothing new written to the Bronze bare repo).

## 0. Dogfood result

Installed `hkit` (same code as `6f876ed`), read-only on alti code:

| Check | Result |
|---|---|
| `hkit doctor --repo <wt>` | `ok`; `harness.yaml` and packs rust/python/typescript valid |
| `hkit verify --layer all` / `--diff --ratchet` | PASS / PASS |
| Bronze probes `probe-h10/h11/h17/h18.sh` | 0 false denials, every expected denial kept |
| Hook events of this coordinator session | 0 false denials |
| Laya cold start (SPEC-H19) | `recommended_pool: bulk_coder`, `fallback_triggered: true`, no forced escalation |
| `hkit-judge pr --base 69548106ea69` | WARN 55.0/C: `suppression_count=31/0` (alti declares no `max_suppressions`; an alti decision, section 4) |
| `hkit curate --bots` | 4 `HG-BOT-SOUL-UNBASELINED` warnings (owner-governed, section 4) |
| `hkit curate` / `curate --digest` | findings 1-3 below |

alti code is unchanged since SPEC-H18 (its `mise run test-all` passed there), so there is no alti spec this round.

## 1. Problem

1. **Gold is mined for the wrong project.** `curate.rs` `refresh_medallion` runs `uv run hkit-medallion run --project-name <p> --repo-dir <repo> --hkit-storage <repo>/.storage --out-dir <repo>/.storage/medallion` and never passes `--project-filter`. `reporting.py:566` defaults it to `"alti"` (also `BronzeConfig.project_filter` `medallion.py:91`, `connectors.py:42`), and the connectors select Bronze sessions by that substring. Result in this repo: `.storage/medallion/apps/cavaco-harness/gold/module_health_top.json` has 50 rows, 46 of them alti worktrees (`/Users/shibuka/orca/workspaces/alti/w7-overview-rail`, ...) and 0 agent-harness ones. Every Gold table the digest refreshes for a non-alti project describes alti: `module_health`, `routing_hit_rates.json` (read by `hkit route`), `laya_weights.json` (read by `hkit route --laya-escalate` and `hkit curate`; agent-harness has `sample_size: 2173`, all alti), `session_signals.parquet` (read by `hkit-dream`). For alti it works only because the default happens to match.
2. **Hotspots that are not modules.** The Gold `module_key` (`reporting.py` `_MH_SQL`) is a session grouping: `<source_type>:<agent>`, an OpenCode session `dir=` (a worktree path) or a governance record id. `route.rs` (CLI) `load_module_health_hotspots` turns every row into a hotspot; a row with no source extension gets `file_lines: 0` and, because its `token_tax_index` is >= 100, `deny HG-CURATE-HOTSPOT`. On alti, `hkit curate` lists 55 hotspots and only 5 are files; the digest's top 5 are `agy_session:antigravity`, `pi_session:pi`, a worktree path, `git_commit:git`, `claude_session:claude`, each with "Schedule surgical de-slop / module split", which nobody can act on.
3. **Fixed 800-line ceiling.** `hkit-core` `route.rs:247` `evaluate_curation_hotspot` denies `file_lines > 800`. alti declares `slop_budget.max_file_lines: 2000`, so its 5 largest files (1085-1891 lines, all within budget) are `deny HG-CURATE-HOTSPOT`. SPEC-H18 moved the judge and the digest de-slop actions to the project budget; this is the last fixed line ceiling in curate.

## 2. Target Behavior

### 2.1 Project filter (AC-1, `curate.rs`)

- Extract the argument list into a pure `fn medallion_args(repo_s: &str, project: &str) -> Vec<String>` (it builds `storage` and `out_dir` from `repo_s` as today) and add `"--project-filter", project` after `"--project-name", project`. `refresh_medallion` calls it; its skip / no-data-ml / status behaviour does not change.
- The data-ml CLI default `--project-filter alti` does not change (section 4 Non-Goals).
- Filter semantics are the connectors' own and do not change: OpenCode `lower(directory) LIKE '%p%'`, Claude `glob("*p*")` over the `-`-encoded `~/.claude/projects` dir names, Antigravity and Pi a substring of the whole transcript (Pi bot sessions bypass the filter). So `project_name` must appear in the repo/worktree path (true for `agent-harness` and `alti`); an alti Antigravity transcript that mentions `agent-harness` can still enter agent-harness Gold, and a short generic name (`app`, `web`) over-matches. Accepted for this spec; tightening the connectors is a separate change.
- Expected downstream shift after the next digest refresh: agent-harness `routing_hit_rates.json` and `laya_weights.json` are rebuilt from agent-harness sessions only, so `hkit route` rankings change, and if fewer than 200 samples remain Laya goes to cold start (SPEC-H19: default weights, no forced escalation). This is the intended result.

### 2.2 File-backed hotspots (AC-2) and project ceiling (AC-3)

- Move `load_module_health_hotspots` and `file_line_hotspots` from `crates/hkit-cli/src/route.rs` to `crates/hkit-cli/src/curate.rs` (route.rs is 738 lines; the move keeps it well under 750). Drop the `main.rs:46` re-export (`pub(crate) use route::{file_line_hotspots, load_module_health_hotspots};`): nothing else uses it; `route.rs` imports `crate::curate::{file_line_hotspots, load_module_health_hotspots}` and `curate.rs` stops importing them from `crate`. `run_curate` stays in `route.rs` and calls the moved functions. Remove the imports the move leaves unused in `route.rs` (`collect_repo_source_files`, `evaluate_curation_hotspot`, `PathBuf` if unused), or clippy `-D warnings` fails.
- Both take the ceiling: `load_module_health_hotspots(repo: &Path, max_file_lines: u32)`, `file_line_hotspots(repo: &Path, max_file_lines: u32)`. Callers (`run_curate` in route.rs, `run_curate_digest` in curate.rs) load it once with `crate::config::load_harness_config(repo).ok().flatten().map(|c| c.slop_budget).unwrap_or_default().max_file_lines` (the same pattern `run_curate_digest` already uses for `budget`; move that load above the hotspot calls).
- In `load_module_health_hotspots`, compute `let repo_canon = canonical_repo(repo);` inside the function (callers and tests may pass a non-canonical path, e.g. macOS `/var/...` -> `/private/var/...`). A row is kept only when `module`'s extension is one `collect_repo_source_files` scans (`rs`, `py`, `ts`, `tsx`, `js`, `jsx`, `html`), the candidate path (`module` if absolute, else `repo_canon.join(module)`) canonicalizes to `canon`, `canon.is_file()`, and `canon.starts_with(&repo_canon)`. Other rows are skipped (`continue`), not emitted with `file_lines: 0`. The JSON fields of a kept row do not change.
- `hkit-core` `evaluate_curation_hotspot(pain_score, rework_count, file_lines, max_file_lines)`: the lines rule becomes `file_lines > max_file_lines`; reason and remediation texts unchanged. The existing core unit tests keep their assertions, passing `800` as the new argument.
- `run_curate_digest` keeps its fallback (`if hotspots.is_empty() { file_line_hotspots(..) }`); with 2.2 an all-session Gold now falls back to files.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/curate.rs` (2.1, 2.2: moved functions, `medallion_args`, `#[cfg(test)] #[path = "curate_tests.rs"] mod curate_tests;`), `crates/hkit-cli/src/curate_tests.rs` (new), `crates/hkit-cli/src/route.rs` (functions removed, `run_curate` loads the ceiling; the hotspot half of `gold_projections_parse_without_uv_on_path` moves to `curate_tests.rs`, the hit-rate half stays), `crates/hkit-cli/src/main.rs` (drop the re-export), `crates/hkit-core/src/route.rs` (2.2 signature, existing tests pass `800`). **No test may run `uv` or read real Bronze:** any test that calls `run_curate_digest` with a non-empty `project_name` sets `HKIT_DATA_ML_DIR` to an empty temp dir under `crate::tests::ENV_LOCK` and restores it after, exactly as `test_refresh_medallion_reports_existing_gold_without_data_ml` does (`curate.rs:293-313`); apply the same isolation to the existing `test_digest_writes_bounded_md_and_hotspots_without_external_writes` (`project_name: testproj` today spawns `uv run hkit-medallion` through `data_ml_dir`'s compile-time fallback). Keep `curate.rs`'s inline `mod tests`; only the AC tests go in `curate_tests.rs`. Tests in `curate_tests.rs`: `// SPEC-H20:AC-1` `medallion_args("/r", "agent-harness")` contains `--project-filter` immediately followed by `agent-harness`, and still `--project-name agent-harness`; `// SPEC-H20:AC-2` a temp repo whose Gold `module_health_top.json` has rows `agy_session:antigravity`, `git_commit:git`, `<another temp dir>/x.py` (existing file outside the repo), `../outside.py`, `docs/a.md`, `pkg.py` (an existing directory) and `src/lib.rs` (existing) returns exactly one hotspot, `src/lib.rs`, with the same fields the old test asserted (pass the non-canonical `std::env::temp_dir()` path); and a repo with a valid `harness.yaml` (`version: 1`, `project_name: h20proj`), the isolation above, and a Gold at the project Gold dir (`.storage/medallion/projects/h20proj/gold/module_health_top.json`) holding only session rows, plus `src/lib.rs`: after `run_curate_digest`, `.storage/curator_hotspots.json` is non-empty and every `module` in it is an existing file; `// SPEC-H20:AC-3` through `run_curate_digest` with the same isolation: a repo with `harness.yaml` `version: 1`, `project_name: h20proj`, `slop_budget: {max_file_lines: 2000}` and a 1891-line `.py` file -> that file's entry in `.storage/curator_hotspots.json` has `rule_id: HG-CURATE-OK`; a repo with no `harness.yaml` and a 751-line file -> `HG-CURATE-HOTSPOT`. Use the temp-dir helpers the existing curate/route tests use; no network, no `uv`. | AC-1, AC-2, AC-3 | — | `cargo fmt --all -- --check && cargo test -p hkit-core route && cargo test -p hkit-cli curate && cargo test -p hkit-cli route && cargo clippy --workspace --all-targets -- -D warnings`; every touched file <= 750 lines formatted |
| **T02** | Coordinator: `docs/tasks/SPEC-H20/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; section 5 | — | T01 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `curate.rs` 343 (about 420 after), `route.rs` (CLI) 738 (about 670 after), `main.rs` re-export line only, `hkit-core/src/route.rs` 672.

## 4. Non-Goals

- No change to the Gold `module_key` (`reporting.py` `_MH_SQL`): making `module_health` per file is a design change for its own spec. This spec only stops curate from presenting session groupings as modules.
- No change to the data-ml CLI default `--project-filter alti` or to `skills/reflect/SKILL.md`'s manual `hkit-medallion` command; only `hkit curate --digest` gets the explicit filter.
- No regeneration or deletion of existing Gold by hand: the next `hkit curate --digest` rewrites it (derived state under `.storage/`).
- No change to the hotspot file scan scope (tests are listed, while `slop_metrics` follows `scan_roots`/packs), to the pain/rework thresholds, or to `HOTSPOT_LIMIT`.
- alti side, for the owner: `max_suppressions: 31` in alti's `harness.yaml` (judge 55/C -> pillar 100, pending since SPEC-H18) and `--approve-bots` for the 4 unbaselined bots. No alti spec here.

## 5. Verification (T02)

With the reinstalled `hkit`: (1) `hkit curate --digest --repo .` -> `.storage/medallion/apps/cavaco-harness/gold/module_health_top.json` has no row containing `/alti/` (rows name agent-harness sessions or worktrees), and `## Hotspots` in `.storage/reports/curator_digest_latest.md` lists only existing files; record `laya_weights.json` `sample_size` (2173 before) and the `routing_hit_rates.json` row count before and after, and the `hkit curate` `laya_calibration` block after; (2) on the alti worktree, `hkit curate` lists only file hotspots, the 5 largest files (1085-1891 lines) are `HG-CURATE-OK` under `max_file_lines: 2000`, and the digest's hotspots are files; (3) `probe-h10/h11/h17/h18.sh` unchanged; `hkit doctor --repo <alti wt>` still `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `cent-ai/hy4-flash-free` (the `cent-ai/deepseek-v4.1-flash-free` free pool was used up; that worker was stopped before any edit) |
| 2 | T02 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_28ac60008968`, `048f579`): as specified; `medallion_args` adds `--project-filter`, the two hotspot functions moved to `curate.rs` (457 lines) with the keep rule in `gold_module_file` (canonical repo, `is_file`, scanned extensions), `route.rs` (CLI) 738 -> 659 lines, the `main.rs` re-export dropped, `evaluate_curation_hotspot` takes the ceiling; 5 AC tests in `curate_tests.rs`, and the existing digest test no longer spawns `uv`. Its first `worker_done` lacked the `taskId` and was resent. Probed with the worker's debug `hkit`: alti `hkit curate` lists 5 file hotspots, all `HG-CURATE-OK` under `max_file_lines: 2000` (installed `hkit`: 55 hotspots, 50 of them session rows).
- T02: `hkit` rebuilt from `ae60c83` and reinstalled. Section 5 (1): after `hkit curate --digest --repo .`, `module_health_top.json` has 0 alti rows (46 before) and names agent-harness sessions and worktrees; `laya_weights.json` `sample_size` 2173 -> 386 (still >= 200, so Laya stays calibrated: `fallback_triggered: false`, `recommended_pool: bulk_coder`); `routing_hit_rates.json` rows 50 -> 44; the digest hotspots are files. They are the legacy alti-derived `tests/` and `common/` copies tracked in this repo (1891-787 lines, `deny` under hkit's 750), a separate follow-up. `hkit verify --diff --ratchet` in this worktree fails only against a stale local `.storage/slop-baseline.json` (`max_file_lines: 748`, 2026-11-26) because `crates/hkit-cli/src/hook.rs` is 749 lines on `main` too; this branch does not touch it.
