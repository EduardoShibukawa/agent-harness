---
type: Spec
id: SPEC-H36
title: Project-Scoped Skill Calibration and Stateless 2-Tool Progressive MCP
description: "Close E4 library/calibration admission gaps (thread receipt_hash/run_id/surface_tree through Probe->Recursion->Calibrate->Landing), add project_skills surface for git-tracked .hkit/skills/<slug>/SKILL.md landed via draft_pr, and deliver deterministic project-optimized skills via stdlib stateless 2026-07-28 2-meta-tool MCP + CLI."
rag_index: false
tags: [spec, e5, skills, mcp, harness2, library, progressive-disclosure, opt-in]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - docs/adr/ADR-H06-progressive-project-skills-mcp.md
  - docs/specs/SPEC-H02-editable-surface-and-evidence.md
  - docs/specs/SPEC-H04-experience-library-and-periodic-calibration.md
  - data-ml/src/hkit_data/surface.py
  - data-ml/src/hkit_data/worktree_probe.py
  - data-ml/src/hkit_data/recursion.py
  - data-ml/src/hkit_data/calibrate.py
  - data-ml/src/hkit_data/library.py
  - schemas/harness2_config.schema.json
created: 2026-11-28T00:00:00Z
updated: 2026-11-28T00:00:00Z
horizon: E5
adrs: [ADR-H04, ADR-H06]
status: active
delivery: implemented-unverified
acs:
  - AC-1
  - AC-2
  - AC-3
  - AC-4
  - AC-5
---

# SPEC-H36 — Project-Scoped Skill Calibration & Progressive 2-Tool MCP

## 1. Context & Problem

`agent-harness` (`hkit`) provides the portable execution floor (`hooks`, `verify`, `blake3` receipts, `packs/`, `intel`), while `E2–E4` (`SPEC-H02`, `SPEC-H03`, `SPEC-H04`) isolate optimization `by_project`. Four concrete code gaps currently block per-project skill evolution and progressive delivery:

1. **Global static coupling in `skills.rs`:** `crates/hkit-cli/src/skills.rs:7-23` embeds 5 fixed skills (`<= 60L`) into 3 `$HOME` directories (omitting `.pi`).
2. **Broken `E4` admission path:** `calibrate.py:124,473` gates `Library.add_entry` behind `library.get("add_entry", False)`, rejected by `schemas/harness2_config.schema.json:40-54` (`additionalProperties: false`); `calibrate.py:476-485` swallows `ValueError`; and `worktree_probe.py` / `recursion.py` do not propagate `receipt_hash`, `run_id`, or `surface_tree`, nor does `calibrate.py:356-380` (`apply_landing`) commit `surface_tree` files onto the staging branch.
3. **`.hkit/` blocked on surface & probe:** `surface.py:41` (`HARD_FORBIDDEN_PATHS`) forbids `".hkit/"` and `worktree_probe.py:59` (`PROTECTED_PROBE_PATHS`) forbids `".hkit/**"`, while `ALLOWED_FILES` uses exact `frozenset` paths rather than globs and `harness2_config.schema.json:17-22` enumerates only 4 surfaces.

## 2. Target Architecture (3 Layers, Zero `hkit-core` Edits)

1. **Layer 1 (`hkit` Portable Base):** Rust core/CLI stays synchronous and verification-authoritative; grader skills (`review`, `verify`, `release`) and `.hkit/*.yaml` remain hard-forbidden.
2. **Layer 2 (`E4` Offline Calibration -> `.hkit/skills/`):** `daily-mine` + `weekly-calibrate` calibrate project skills offline, verify `receipt_hash`/`run_id`, and land git-tracked `.hkit/skills/<slug>/SKILL.md` (`<= 200L`) **only via human-reviewed `draft_pr`** (never runtime LLM synthesis, never unlanded `.storage/` prompt injection).
3. **Layer 3 (`hkit-mcp` Stateless Progressive Delivery + CLI Parity in `data-ml/`):** Pure-stdlib `2026-07-28` MCP (`stdio` + optional stateless HTTP, zero `Mcp-Session-Id`, zero external MCP SDK) + `hkit-skills` CLI, exposing **strictly 2 meta-tools** (`<= 400` turn-1 tokens across all 4 hosts):
   - `hkit_discover_skills(repo, query?, changed_paths?)` -> bounded index (`<= 15` items, `<= 1.5 KB`).
   - `hkit_load_skill(repo, name, changed_paths?)` -> validated `SKILL.md` + redacted bounded `.storage/jit_context.json` slice (total payload `<= 8 KB`).

## 3. Acceptance Criteria

- **AC-1 (Complete `E4` Admission & Landing Pipeline):** Add `add_entry: boolean` (default `false`) to `library` and `"project_skills"` to `editable_surface` enum in `schemas/harness2_config.schema.json`. Propagate `receipt_hash` / `run_id` (captured from Probe's `.storage/receipts/latest.json` before worktree cleanup) and `surface_tree` through `worktree_probe.ProbeResult -> recursion.run_cycle -> calibrate.weekly_calibrate`. Replace `contextlib.suppress(ValueError)` at `calibrate.py:476` with deterministic rejection recording, and update `apply_landing` (`calibrate.py:356-380`) to write and commit `surface_tree` files onto the disposable staging/draft-PR branch (`gh pr create`).
- **AC-2 (Scoped `project_skills` Surface & Guardrails):** Add `"project_skills"` in `surface.py` permitting `.hkit/skills/<slug>/SKILL.md` (`^[a-z0-9][a-z0-9_-]{1,48}$`, explicitly forbidding `review`, `verify`, `release`, and `hkit-*` slugs) while keeping `.hkit/*.yaml` and `HARD_FORBIDDEN_PATHS` blocked. Enforce `<= 200` lines, YAML frontmatter, no `{{`/`{%`, no `BANNED_TOKENS`, `redact_text`, and `assert_no_protected_paths`. Update `worktree_probe.py` to materialize and snapshot `.hkit/skills/<slug>/SKILL.md` in probe sandboxes without triggering `_tampered_paths`.
- **AC-3 (Stdlib 2-Tool `hkit-mcp` + `hkit-skills` CLI):** Add `data-ml/src/hkit_data/skills_mcp.py` (`<= 300L` formatted) and `[project.scripts]` entries `hkit-mcp` / `hkit-skills` in `data-ml/pyproject.toml` (using stdlib `hashlib.sha256` or optional `blake3` dep, lazy imports for `< 5ms` startup). Require explicit `repo` per request (stateless worktree isolation), validate on read via `surface.validate_tree` + `redact_text` + `assert_no_protected_paths`, cap `hkit_load_skill` (skill + redacted `jit_context` slice) at `<= 8 KB`, log `(skill, digest, git_sha_or_dirty)` to `.storage/`, and never read `active_candidate.json` or call LLMs. Register in pilot hosts via host MCP config without modifying `crates/hkit-cli/src/main.rs`.
- **AC-4 (Zero Turn-1 Context Bloat & Absent Fallback):** `tools/list` schema payload is `<= 400` tokens (`O(1)`); `hkit_discover_skills` output is `<= 1.5 KB`; missing `.hkit/skills/` returns `items: []` in `< 5ms` with `$0` cost.
- **AC-5 (Fail-Closed Negative & Provenance Tests):** `data-ml/tests/test_skills_mcp.py` + `test_calibrate.py` prove: (a) rejection of symlinks, path traversal, `.hkit/*.yaml` overrides, `hkit-*`/grader slugs, `BANNED_TOKENS`, and `alti` leaks; (b) `E4` `add_entry` rejects missing/tampered `receipt_hash` and `apply_landing` commits `.hkit/skills/` into staging worktree; (c) concurrent isolated `repo` reads; (d) `tools/list` `<= 400`-token and `hkit_load_skill` `<= 8 KB` bounds.

## 4. Non-Goals

- Zero edits to `crates/hkit-core/` or `crates/hkit-cli/src/main.rs` (`749/750L`).
- Do **not** remove the 5 skills from `crates/hkit-cli/src/skills.rs` until `ADR-H06` Phase B A/B passes (`opencode` + `pi`).
- No `hkit verify` or hook (`PreToolUse`/`Stop`) logic moved into MCP.

## 5. Verification (Fail-Closed)

`cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q`, `uv run pytest harness/tests/ -q`, and `hkit verify --diff --repo .` PASS.

## 6. Log

- 2026-12-11: status `draft` -> `active`. The code had shipped without AC citations or task
  coverage, so the contract gate reported every AC as uncovered. Added the `SPEC-H36:AC-1..AC-5`
  citations to `test_calibrate.py`, `test_surface.py` and `test_skills_mcp.py`, and recorded the
  shipped work as retroactive tasks `docs/tasks/SPEC-H36/T01..T04`.
