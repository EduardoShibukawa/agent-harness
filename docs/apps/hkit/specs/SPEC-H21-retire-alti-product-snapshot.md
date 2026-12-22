---
type: Spec
id: SPEC-H21
title: Retire the alti Product Snapshot (Subtraction)
description: "Delete the alti product snapshot this repo still tracks (`src/`, `common/`, the product tests under `tests/`) and the `harness/` scripts and Makefiles that only drive that product; keep the two fixture sets hkit's own tests read; the root pytest runs `harness/tests` and the Python dependencies used only by the snapshot are dropped."
rag_index: false
tags: [spec, subtraction, true-deletion, legacy, alti, pytest, mise]
related:
  - docs/specs/SPEC-H20-curate-project-scope-and-file-hotspots.md
  - pyproject.toml
  - mise.toml
  - harness/tests/test_harness_contract.py
  - harness/tests/test_harness_install.py
  - harness/scripts/orchestrate_dispatch.py
updated: 2026-11-27T12:00:00Z
horizon: V1
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`git ls-files src common` is empty; every path in `git ls-files tests` is under `tests/fixtures/hooks/` or is `tests/fixtures/tui/demo.py`; `pyproject.toml` `[tool.pytest.ini_options] testpaths` is `[\"harness/tests\"]`, so root `uv run pytest -q` (the `harness.yaml` python verify command) runs `harness/tests` with more than 0 tests and no product-skip header; `mise.toml` has no `test-python` task and `test-all` still depends on `test`, `test-harness`, `test-data-ml`, `test-catalogs` and `test-adapters`."
  AC-2: "`harness/scripts/` has none of `statechart.py`, `run_langfuse_eval.py`, `setup_langfuse_evals.py`, `ui_smoke.py`, `ui_smoke_measure.py`, `ui_smoke_scenarios.py`, `verify.py`; `harness.mk`, `harness/harness.mk`, `harness/fixtures/` and `harness/tests/test_verify_ui_flag.py` do not exist; the validator brief `orchestrate_dispatch.py` writes names no deleted script."
---

# SPEC-H21 — Retire the alti Product Snapshot (Subtraction)

> **Baseline:** `main` @ `0eec617` (SPEC-H20 merged). **Horizon:** V1 (Subtraction-First, CLAUDE.md invariant 4). **Review (Gemini):** r1 `ctx_e8de17ed8bbf` FAIL, 1 P0 (`orchestrate_dispatch.py` cannot be imported alone: the AC-2 test loads `orchestrate.py`, as `test_orchestrate.py` does), 2 P1 (`ruff format --check` in T02's check; T03 doc lines `CLAUDE.md:31,40`, `PLAN_MASTER.md:311,320-321`, no `ARCHITECTURE.md` change), 3 P2 (the mise test also asserts `test-harness` and `test-all`; 105 `tests/` files and an exact `git rm` filter; `make sync` in the brief); report `.storage/handoff/spec-h21-review-r1.md`, all applied. Its simulation of T01+T02 on a copy passed (114 harness tests, ruff, `eval-pipeline`/`ci-gate`, `hook_payload`, `test_verify_cli`, bun). All narrow, so execution starts without an r2 (memory `spec-review-loop-cap`). **Source:** owner chose option 1 of the post-H20 list ("Merge e 1", 2026-11-27; nothing was left to merge: every branch is 0 commits ahead of `origin/main`).

## 1. Problem

This repo still tracks a copy of the alti product it was split from. Since SPEC-H20 the curate digest lists real repo files, and those copies are its top hotspots (`tests/integration/test_focused_workspace.py` 1891 lines, `tests/unit/test_routing.py` 1695, `tests/ui/test_ui_js.py` 1658, `tests/test_deploy_manifests.py` 1161, `common/tracing.py` 787; all `deny` under hkit's 750).

Measured on `0eec617`:

| Path | Tracked files | What it is | Who uses it |
|---|---|---|---|
| `src/` | 99 | alti copilot app (FastAPI, routing, UI JS/CSS, a 3003-line `train.csv`) | only `tests/` and the `harness/scripts` below |
| `common/` | 8 | alti shared leaf (`tracing.py`, `money.py`, ...) | only `src/`, `tests/`, `ui_smoke_measure.py` |
| `tests/` (except fixtures below) | 105 | alti product tests, `conftest.py` that skips 74 modules needing `altpay`/`etl`, `tests/fixtures/ui-contract/` (22 JSON, one 6808 lines) | `uv run pytest tests/`: 112 passed, 74 skipped; every passing test exercises `src/` (`test_ui_js` 35, `test_sanitize_property` 34, `test_blocks` 10, ...), none exercises hkit |
| `tests/fixtures/hooks/**` | 20 | host hook payloads | **kept**: `hkit-core/src/hook_payload.rs` `include_str!` |
| `tests/fixtures/tui/demo.py` | 1 | TUI demo | **kept**: `data-ml/tests/test_verify_cli.py` |
| `harness/scripts/{statechart,run_langfuse_eval,setup_langfuse_evals}.py` | 3 | alti verifiers | import `altpay` (never vendored) or `src.config`: already broken or break with `src/` gone |
| `harness/scripts/{ui_smoke,ui_smoke_measure,ui_smoke_scenarios,verify}.py` | 4 | alti browser smoke (`verify.py` only runs `ui_smoke.py`) | `ui_smoke_measure.py` imports `src`/`common`; only `harness/tests/test_verify_ui_flag.py` and the Makefiles call them |
| `harness.mk`, `harness/harness.mk` | 2 | alti make targets (`ui-smoke`, `verify-visual`, `eval-langfuse`, `self-improve-daemon`, ...) | no Makefile exists ("No Makefile by design", `mise.toml`); nothing includes them |
| `harness/fixtures/ui-overview-1440x900-{before,after}.png` | 2 | screenshots | referenced nowhere |

Python dependencies used only by the snapshot (`pyproject.toml`): `fastapi`, `uvicorn`, `httpx`, `pydantic`, `python-dotenv` (group `runtime`), the whole `otel` group, `hypothesis` (`dev`). `harness/` still uses `pyyaml`, `duckdb` and `jsonschema`.

## 2. Target Behavior

### 2.1 Product snapshot (AC-1, T01)

- `git rm -r src common`, and every tracked path under `tests/` except `tests/fixtures/hooks/**` and `tests/fixtures/tui/demo.py` (this includes `tests/__init__.py`, `tests/conftest.py`, `tests/WORKSPACE-SMOKE.md`, both CSVs and `tests/fixtures/ui-contract/`). Never `git rm -r tests`; use exactly `git ls-files -z tests | grep -zvE '^(tests/fixtures/hooks/|tests/fixtures/tui/demo\.py$)' | xargs -0 git rm -q` (105 files).
- `pyproject.toml`: `description` drops "and the vendored product snapshot it is tested against"; group `runtime` keeps only `pyyaml` and `duckdb` (same pins), with its comment rewritten for `harness/`; the `otel` group is deleted and removed from `default-groups`; `dev` drops `hypothesis`; `testpaths = ["harness/tests"]`; `markers` keeps none of the snapshot's markers (no remaining test uses one: `harness/tests` uses only `parametrize`/`skipif`), so the `markers` key is deleted. Then `uv lock` regenerates `uv.lock`.
- `mise.toml`: delete `[tasks.test-python]`; `test-harness` runs `uv run pytest -q` (all of `harness/tests` through `testpaths`; today it runs 5 of its 10 files, and all 122 tests pass); `test-all` drops `test-python` from `depends`.
- `harness.yaml` does not change: its python `uv run pytest -q` now collects `harness/tests` instead of 112 snapshot tests.
- `harness/tests/test_harness_contract.py` `test_mise_toml_declares_tools_judge_and_no_silent_install`: drop `test-python` from the required tasks, and assert it is absent, `tasks["test-harness"]["run"] == "uv run pytest -q"` and `tasks["test-all"]["depends"] == ["test", "test-harness", "test-data-ml", "test-catalogs", "test-adapters"]`.

### 2.2 Product-only harness scripts (AC-2, T02)

- `git rm` the 7 scripts of section 1, `harness/tests/test_verify_ui_flag.py`, `harness.mk`, `harness/harness.mk`, `harness/fixtures/`.
- `harness/scripts/orchestrate_dispatch.py` (about line 350, the "Behavioral evidence" item of the validator brief): replace the `verify.py --fast` / `--browser` and `statechart.py` mentions with `hkit verify --layer all`; the rest of the item is unchanged. In the same function (about line 369) `run make sync before anything else` becomes `run uv sync before anything else` (no Makefile exists).

### 2.3 Tests

One True Deletion test per AC, the pattern `harness/tests/test_harness_install.py::test_legacy_harness_hooks_retired` already uses (it guards a re-vendoring by a merge or a worker copying from alti, which would bring the 750-line hotspots and the dependency set back):

- `# SPEC-H21:AC-1` in `harness/tests/test_harness_contract.py`: `git ls-files src common tests` (run with `cwd=ROOT`) returns only the kept fixture paths, and `tomllib` reads `testpaths == ["harness/tests"]`; the mise assertions extend the existing test (no new test for them).
- `# SPEC-H21:AC-2` in `harness/tests/test_harness_install.py`: the deleted paths of 2.2 do not exist, and the validator brief contains neither `verify.py`, `statechart.py` nor `make sync`. `orchestrate_dispatch.py` cannot be imported alone (it is `exec`-loaded by `orchestrate.py`; a direct load raises `NameError: argparse`): load `ROOT / "harness" / "scripts" / "orchestrate.py"` with `importlib.util.spec_from_file_location("orch", ...)` exactly as `harness/tests/test_orchestrate.py` (about line 321) does, and assert on `orch.render_brief({"name": "p"}, {"id": "v", "role": "validator"}, "w1")` (call the function, do not grep the source file).

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | Deletions of 2.1 (`src/`, `common/`, `tests/` except the kept fixtures); `pyproject.toml`, `uv.lock` (`uv lock`), `mise.toml`, `harness/tests/test_harness_contract.py` | AC-1 | — | `uv run pytest -q` (> 0 passed, 0 failed, no "test modules skipped" header) && `uv run ruff format --check . && uv run ruff check .` && `cargo test -p hkit-core hook_payload` && `cd data-ml && uv run pytest -q tests/test_verify_cli.py` && `git ls-files src common` empty |
| **T02** | Deletions of 2.2; `harness/scripts/orchestrate_dispatch.py`, `harness/tests/test_harness_install.py` | AC-2 | — | `uv run pytest -q harness/tests/` && `uv run ruff format --check harness/ && uv run ruff check harness/` && `bun test harness/agent-catalogs/catalog.test.js` |
| **T03** | Coordinator: `docs/tasks/SPEC-H21/*`, this spec (`status: active`, log), `docs/INDEX.md`, `CLAUDE.md:31,40` (the `pytest (tests/)` comment and the `tests/conftest.py` note), `PLAN_MASTER.md:311,320-321`, `harness/README.md` (drop the deleted `harness.mk` and script entries and the stale `make`/`hooks/` references); `ARCHITECTURE.md` names none of the deleted paths and does not change; section 5 | — | T01, T02 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

T01 and T02 own disjoint files and run in parallel.

## 4. Non-Goals

- No move of the kept fixtures (`tests/fixtures/hooks/`, `tests/fixtures/tui/`) to the crates or `data-ml/`: two paths, two readers, no hotspot.
- No audit of the rest of `harness/` (`governance/` alti GOV docs and `feedback_ledger.jsonl`, the legacy `harness/skills/` copies, `ui_snapshot.py`, `check_ui_verdict.py`, `golden/alti_efficiency_baseline.json`), of `specs/` (legacy, `contract.legacy`) or of `plugins/`: a separate spec if the owner wants it.
- No edit of historical docs that name deleted files (`docs/specs/*`, `docs/tasks/*`, `docs/reports/*`, `harness/governance/*`, `specs/*`).
- No change to `harness.yaml`, to `data-ml/` or to the Rust crates: Rust tests name `src/copilot/...` and `tests/unit/...` only as string fixtures in temp repos.
- No refresh of `.storage/slop-baseline.json` or Gold by hand (derived state; the stale local baseline is a separate owner decision).

## 5. Verification (T03)

(1) `git ls-files | wc -l` before (633) and after; (2) `hkit curate --digest --repo .`: `## Hotspots` in `.storage/reports/curator_digest_latest.md` names no deleted path; record the new top 5; (3) `mise run test-all` and `mise run ci-gate` pass, with the Python suite count (before: 112 passed + 74 skipped in `tests/`, 122 in `harness/tests`); (4) `hkit doctor --repo .` `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01, T02 | `opencode/hy4-flash-free` (first started on `cent-ai/hy4-flash-free`, which kept retrying "model temporarily unavailable"; both stopped before any edit) |
| 2 | T03 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_592eaf7e68be`, `00b430e`): as specified; 212 files deleted (99 `src/`, 8 `common/`, 105 `tests/`), 21 fixtures kept; `uv lock` dropped the snapshot packages; RED `AssertionError: mise.toml must not declare test-python`; root `uv run pytest -q` 123 passed with no skip header.
- T02 (`ctx_5605bf0dd63a`, `5e43e55`): as specified; 11 paths deleted (7 scripts, `test_verify_ui_flag.py`, both `harness.mk`, `harness/fixtures/`), the two `render_brief` strings replaced; RED `AssertionError: alti-only path still present: harness/scripts/statechart.py`; `harness/tests` 115 passed.
- T03: after both merges root `uv run pytest -q` 116 passed. Section 5: (1) `git ls-files` 633 -> 413; (2) `hkit curate --digest --repo .` hotspots are hkit files only (`hook.rs` 749, `efficiency_eval.py` 748, `eval.py` 741, `tool_spans.rs` 739, `hook_state.rs` 738, all `allow`); (3) `mise run test-all` exit 0 (cargo 216 + 4 + 3 + 184, `test-harness` 116, data-ml 358, catalogs 11, adapters 37) and `mise run ci-gate` exit 0; (4) `hkit doctor --repo .` `ok`; `hkit verify --layer contract` PASS. `harness/README.md` rewritten for the current `harness/` (it still described the product-era Makefile and `hooks/`).
