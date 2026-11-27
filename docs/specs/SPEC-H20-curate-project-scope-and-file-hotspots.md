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
updated: 2026-11-27T05:30:00Z
horizon: V2
adrs: []
status: draft
acs:
  AC-1: "The medallion command that `hkit curate --digest` runs passes `--project-filter <project_name>` next to `--project-name <project_name>` (same value), for any non-empty `project_name`; an empty `project_name` still skips the refresh."
  AC-2: "Curate hotspots built from Gold `module_health_top.json` keep only rows whose `module` has a source extension (`.rs`, `.py`, `.ts`, `.tsx`) and resolves to an existing file inside the canonical repo; rows such as `agy_session:antigravity`, `git_commit:git`, an absolute path of another worktree, or `../x.py` outside the repo are dropped. When no row is kept, `hkit curate --digest` lists the file-line hotspots, as it does today for an empty Gold."
  AC-3: "`evaluate_curation_hotspot` denies on lines when `file_lines > max_file_lines`, where `max_file_lines` is the project's `harness.yaml` `slop_budget.max_file_lines` (750 with no `harness.yaml`, an unreadable one, or no `slop_budget`); the pain (>= 100) and rework (>= 10) rules do not change. With `max_file_lines: 2000`, a 1891-line source file is `HG-CURATE-OK`; with no `harness.yaml`, a 751-line file is `HG-CURATE-HOTSPOT`."
---

# SPEC-H20 — Curate Project Scope and File Hotspots (post-H19 alti Dogfood)

> **Baseline:** `main` @ `6f876ed` (SPEC-H17..H19 merged). **Horizon:** V2 (self-improvement loop inputs). **Source:** owner chose "nova rodada de dogfood no alti" (2026-11-27), then "Sim" to fixing the hkit findings. Dogfood worktree `alti/dogfood-h12` @ `3ec7285` (same tree as alti `main` @ `a27fd30`; reused, nothing new written to the Bronze bare repo).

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

1. **Gold is mined for the wrong project.** `curate.rs` `refresh_medallion` runs `uv run hkit-medallion run --project-name <p> --repo-dir <repo> --hkit-storage <repo>/.storage --out-dir <repo>/.storage/medallion` and never passes `--project-filter`. `reporting.py:566` defaults it to `"alti"` (also `BronzeConfig.project_filter` `medallion.py:91`, `connectors.py:42`), and the connectors select Bronze sessions by that substring. Result in this repo: `.storage/medallion/projects/agent-harness/gold/module_health_top.json` has 50 rows, 46 of them alti worktrees (`/Users/shibuka/orca/workspaces/alti/w7-overview-rail`, ...) and 0 agent-harness ones. Every Gold table the digest refreshes for a non-alti project (module health, routing outcomes, Laya calibration inputs) describes alti; for alti it works only because the default happens to match.
2. **Hotspots that are not modules.** The Gold `module_key` (`reporting.py` `_MH_SQL`) is a session grouping: `<source_type>:<agent>`, an OpenCode session `dir=` (a worktree path) or a governance record id. `route.rs` (CLI) `load_module_health_hotspots` turns every row into a hotspot; a row with no source extension gets `file_lines: 0` and, because its `token_tax_index` is >= 100, `deny HG-CURATE-HOTSPOT`. On alti, `hkit curate` lists 55 hotspots and only 5 are files; the digest's top 5 are `agy_session:antigravity`, `pi_session:pi`, a worktree path, `git_commit:git`, `claude_session:claude`, each with "Schedule surgical de-slop / module split", which nobody can act on.
3. **Fixed 800-line ceiling.** `hkit-core` `route.rs:247` `evaluate_curation_hotspot` denies `file_lines > 800`. alti declares `slop_budget.max_file_lines: 2000`, so its 5 largest files (1085-1891 lines, all within budget) are `deny HG-CURATE-HOTSPOT`. SPEC-H18 moved the judge and the digest de-slop actions to the project budget; this is the last fixed line ceiling in curate.

## 2. Target Behavior

### 2.1 Project filter (AC-1, `curate.rs`)

- Extract the argument list into a pure `fn medallion_args(repo_s: &str, project: &str) -> Vec<String>` (it builds `storage` and `out_dir` from `repo_s` as today) and add `"--project-filter", project` after `"--project-name", project`. `refresh_medallion` calls it; its skip / no-data-ml / status behaviour does not change.
- The data-ml CLI default `--project-filter alti` does not change (section 3 Non-Goals).

### 2.2 File-backed hotspots (AC-2) and project ceiling (AC-3)

- Move `load_module_health_hotspots` and `file_line_hotspots` from `crates/hkit-cli/src/route.rs` to `crates/hkit-cli/src/curate.rs` (route.rs is 738 lines; the move keeps it well under 750). `main.rs` re-exports them from `curate` instead of `route` (or callers import `crate::curate::...` directly; drop the re-export if nothing else needs it). `run_curate` stays in `route.rs` and calls the moved functions.
- Both take the ceiling: `load_module_health_hotspots(repo: &Path, max_file_lines: u32)`, `file_line_hotspots(repo: &Path, max_file_lines: u32)`. Callers (`run_curate` in route.rs, `run_curate_digest` in curate.rs) load it once with `crate::config::load_harness_config(repo).ok().flatten().map(|c| c.slop_budget).unwrap_or_default().max_file_lines` (the same pattern `run_curate_digest` already uses for `budget`; move that load above the hotspot calls).
- In `load_module_health_hotspots`, a row is kept only when `module` ends with `.rs`, `.py`, `.ts` or `.tsx`, the candidate path (`module` if absolute, else `repo.join(module)`) canonicalizes, and the canonical path starts with the canonical repo. Other rows are skipped (`continue`), not emitted with `file_lines: 0`. The JSON fields of a kept row do not change.
- `hkit-core` `evaluate_curation_hotspot(pain_score, rework_count, file_lines, max_file_lines)`: the lines rule becomes `file_lines > max_file_lines`; reason and remediation texts unchanged. The existing core unit tests keep their assertions, passing `800` as the new argument.
- `run_curate_digest` keeps its fallback (`if hotspots.is_empty() { file_line_hotspots(..) }`); with 2.2 an all-session Gold now falls back to files.

## 3. Leaf Tasks

| ID | Scope (<= 5 files) | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | `crates/hkit-cli/src/curate.rs` (2.1, 2.2: moved functions, `medallion_args`, `#[cfg(test)] #[path = "curate_tests.rs"] mod curate_tests;`), `crates/hkit-cli/src/curate_tests.rs` (new), `crates/hkit-cli/src/route.rs` (functions removed, `run_curate` loads the ceiling; the hotspot half of `gold_projections_parse_without_uv_on_path` moves to `curate_tests.rs`, the hit-rate half stays), `crates/hkit-cli/src/main.rs` (re-export), `crates/hkit-core/src/route.rs` (2.2 signature, existing tests pass `800`). Tests in `curate_tests.rs`: `// SPEC-H20:AC-1` `medallion_args("/r", "agent-harness")` contains `--project-filter` immediately followed by `agent-harness`, and still `--project-name agent-harness`; `// SPEC-H20:AC-2` a temp repo whose Gold `module_health_top.json` has rows `agy_session:antigravity`, `git_commit:git`, `<another temp dir>/x.py` (existing file outside the repo), `../outside.py`, `docs/a.md` and `src/lib.rs` (existing) returns exactly one hotspot, `src/lib.rs`, with the same fields the old test asserted; a Gold (at `.storage/medallion/gold`, with a `harness.yaml` that has no `project_name`, so the medallion refresh is skipped and no `uv` runs) with only session rows makes `run_curate_digest`'s hotspot list come from files (assert on `.storage/curator_hotspots.json`: every `module` is an existing file); `// SPEC-H20:AC-3` with `harness.yaml` `slop_budget: {max_file_lines: 2000}` a 1891-line `.py` file from `file_line_hotspots` is `HG-CURATE-OK`, with no `harness.yaml` a 751-line file is `HG-CURATE-HOTSPOT`. Use the temp-dir helpers the existing curate/route tests use; no network, no `uv`. | AC-1, AC-2, AC-3 | — | `cargo fmt --all -- --check && cargo test -p hkit-core route && cargo test -p hkit-cli curate && cargo test -p hkit-cli route && cargo clippy --workspace --all-targets -- -D warnings`; every touched file <= 750 lines formatted |
| **T02** | Coordinator: `docs/tasks/SPEC-H20/*`, this spec (`status: active`, log), `docs/INDEX.md`; rebuild and reinstall `hkit`; section 5 | — | T01 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

Line budgets before: `curate.rs` 343 (about 420 after), `route.rs` (CLI) 738 (about 670 after), `main.rs` re-export line only, `hkit-core/src/route.rs` 672.

## 4. Non-Goals

- No change to the Gold `module_key` (`reporting.py` `_MH_SQL`): making `module_health` per file is a design change for its own spec. This spec only stops curate from presenting session groupings as modules.
- No change to the data-ml CLI default `--project-filter alti` or to `skills/reflect/SKILL.md`'s manual `hkit-medallion` command; only `hkit curate --digest` gets the explicit filter.
- No regeneration or deletion of existing Gold by hand: the next `hkit curate --digest` rewrites it (derived state under `.storage/`).
- No change to the hotspot file scan scope (tests are listed, while `slop_metrics` follows `scan_roots`/packs), to the pain/rework thresholds, or to `HOTSPOT_LIMIT`.
- alti side, for the owner: `max_suppressions: 31` in alti's `harness.yaml` (judge 55/C -> pillar 100, pending since SPEC-H18) and `--approve-bots` for the 4 unbaselined bots. No alti spec here.

## 5. Verification (T02)

With the reinstalled `hkit`: (1) `hkit curate --digest --repo .` -> `.storage/medallion/projects/agent-harness/gold/module_health_top.json` has no row containing `/alti/` (rows name agent-harness sessions or worktrees), and `## Hotspots` in `.storage/reports/curator_digest_latest.md` lists only existing files; (2) on the alti worktree, `hkit curate` lists only file hotspots, the 5 largest files (1085-1891 lines) are `HG-CURATE-OK` under `max_file_lines: 2000`, and the digest's hotspots are files; (3) `probe-h10/h11/h17/h18.sh` unchanged; `hkit doctor --repo <alti wt>` still `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `cent-ai/deepseek-v4.1-flash-free` (fallback `cent-ai/hy4-flash-free`) |
| 2 | T02 (coordinator) | — |
