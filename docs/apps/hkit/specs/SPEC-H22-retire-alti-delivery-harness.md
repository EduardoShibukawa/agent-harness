---
type: Spec
id: SPEC-H22
title: Retire the alti-era Delivery Harness (Subtraction)
description: "Delete the alti-era delivery tooling left in `harness/` after SPEC-H21: `harness/scripts/` (orchestrate, reflect, retry_worker, ui_snapshot, check_ui_verdict), the legacy `harness/skills/` and `harness/agent-settings.json` (wired to the retired `harness/hooks/`), and `harness/governance/` (alti GOV docs and the alti ARCH feedback ledger that the medallion mines as agent-harness evidence), with their tests."
rag_index: false
tags: [spec, subtraction, true-deletion, legacy, alti, harness, governance]
related:
  - docs/specs/SPEC-H21-retire-alti-product-snapshot.md
  - harness/tests/test_harness_contract.py
  - harness/tests/test_harness_install.py
  - data-ml/src/hkit_data/medallion.py
  - data-ml/src/hkit_data/reporting.py
updated: 2026-11-27T14:00:00Z
horizon: V1
adrs: []
status: active
delivery: implemented-unverified
acs:
  AC-1: "`git ls-files harness/scripts harness/skills harness/governance harness/agent-settings.json` is empty; `harness/tests/` has no `test_orchestrate.py`, `test_retry_worker.py`, `test_ui_snapshot.py`, `test_check_ui_verdict.py`, and no test reads a deleted path; root `uv run pytest -q` still runs more than 0 tests and passes."
---

# SPEC-H22 — Retire the alti-era Delivery Harness (Subtraction)

> **Baseline:** `EduardoShibukawa/spec-h21` @ `9e53a51` (SPEC-H21, PR #19 open; this branch stacks on it). **Horizon:** V1 (Subtraction-First). **Review (Gemini):** r1 `ctx_ffd7a2fbf12a` WARN, 0 P0, 1 P1 (an ignored `harness/scripts/__pycache__/` survives `git rm`, so an `exists()` check fails in a used checkout: the test checks `git ls-files` instead), 2 P2 (`json` import and docstrings in `test_harness_install.py`; 414 files on this branch, and the SPEC-H21:AC-2 `render_brief` clause is superseded); report `.storage/handoff/spec-h22-review-r1.md`, all applied. Its simulation of T01 on a copy passed (pytest, data-ml, bun, ruff, `hkit verify --layer contract`). No r2 (memory `spec-review-loop-cap`). **Source:** owner "Sim, pode fazer" (2026-11-27) to the SPEC-H21 follow-up "the rest of the `harness/` legacy can be the next subtraction spec".

## 1. Problem

SPEC-H21 removed the alti product; the delivery workflow the alti repo used around it is still here. Measured on `9e53a51`:

| Path | Files / lines | What it is | Who uses it |
|---|---|---|---|
| `harness/scripts/` | 7 / 1712 | `orchestrate.py` (+ exec-loaded `orchestrate_parse.py`, `orchestrate_dispatch.py`), `reflect.py`, `retry_worker.py`, `ui_snapshot.py` (adapter for the JSON of the `verify.py` SPEC-H21 deleted), `check_ui_verdict.py` | only `harness/skills/*` and their own tests; the installed skills (root `skills/`, `hkit install-user`) and `crates/` never call them (`verify_tests.rs` names `orchestrate.py` only as a path-classification string) |
| `harness/skills/` | 9 | alti-era skill copies (`reconcile`, `route-audit`, `statechart`, `verify-preprod`, ... citing `make`, `verify_preprod`, `data/`) | only `test_harness_contract.py` / `test_harness_install.py`; `hkit install-user` installs root `skills/` (`hkit-*`) |
| `harness/agent-settings.json` | 1 | Claude hook wiring to `harness/hooks/agent-hook.ts`, retired long ago | only `test_harness_install.py` (checks it is valid JSON) |
| `harness/governance/` | 6 | alti `GOV-001..005` and `feedback_ledger.jsonl` (70 alti `ARCH-*` records: `src/copilot/agent.py`, `altpay/...`) | `reflect.py`; and the medallion: `reporting.py` `run --repo-dir <repo>` reads `<repo>/harness/governance/{feedback_ledger.jsonl,*.md}`, so agent-harness Silver holds 70 `feedback_ledger` + 5 `governance_doc` rows of alti evidence (75 of 723) |
| `harness/tests/test_{orchestrate,retry_worker,ui_snapshot,check_ui_verdict}.py` | 4 / 882 | tests of the scripts above | — |

`data-ml` `_ingest_feedback_ledger` and `_ingest_governance_docs` return 0 for a missing path (`medallion.py:250`, `:299`), so the medallion needs no change.

## 2. Target Behavior

### 2.1 Deletions (T01)

- `git rm -r -q harness/scripts harness/skills harness/governance` and `git rm -q harness/agent-settings.json harness/tests/test_orchestrate.py harness/tests/test_retry_worker.py harness/tests/test_ui_snapshot.py harness/tests/test_check_ui_verdict.py`.
- `harness/tests/test_harness_contract.py`: delete `test_structured_contracts_and_feedback_ledger`, `_skill_names`, `test_generated_agent_config_derives_from_canonical_sources` and `test_orchestrate_and_release_skills_declare_invariants` (their subjects are deleted; the `.claude/`/`.opencode/` not-tracked check already lives in `test_harness_install.py::test_generated_agent_dirs_not_tracked`), the `AGENT_SETTINGS` and `CANONICAL_SKILLS` constants, any import left unused, and the module docstring's mention of them.
- `harness/tests/test_harness_install.py`: delete `test_canonical_skills_have_valid_stubs` and the constants it alone uses; in `test_alti_only_harness_scripts_retired` (SPEC-H21:AC-2) drop the `render_brief` half (its module is deleted; this supersedes the validator-brief clause of SPEC-H21:AC-2) and the `importlib.util` and `json` imports, keep the path list, add `harness/scripts`, `harness/skills`, `harness/governance` and `harness/agent-settings.json` to it, and assert `git ls-files -- <paths>` (subprocess, `cwd=ROOT`) prints nothing instead of `not exists()` (an ignored `__pycache__/` survives `git rm`, so `exists()` fails in a used checkout); put `# SPEC-H22:AC-1` on the line after `# SPEC-H21:AC-2` (one test, two citations). Update the module docstring (no skill stubs or agent settings any more) and the test's docstring (no validator brief).

### 2.2 Effect on Gold (no code change)

After the next `hkit curate --digest`, agent-harness Silver has no `feedback_ledger` or `governance_doc` rows; alti keeps its own `harness/governance/` (its repo, Bronze, untouched).

## 3. Leaf Tasks

| ID | Scope | ACs | Deps | Acceptance Check |
|---|---|---|---|---|
| **T01** | Deletions of 2.1; `harness/tests/test_harness_contract.py`, `harness/tests/test_harness_install.py` | AC-1 | — | `uv run pytest -q` (> 0 passed, 0 failed) && `uv run ruff format --check . && uv run ruff check .` && `git ls-files harness/scripts harness/skills harness/governance harness/agent-settings.json` empty && `cd data-ml && uv run pytest -q tests/test_medallion.py tests/test_bronze_jail.py tests/test_wave7.py tests/test_evidence.py` |
| **T02** | Coordinator: `docs/tasks/SPEC-H22/*`, this spec (`status: active`, log), `docs/INDEX.md`, `harness/README.md` (drop the `scripts/`, `skills/`, `governance/` rows); section 5 | — | T01 | `hkit verify --layer contract`, `mise run test-all`, `mise run ci-gate` |

## 4. Non-Goals

- `plugins/harness-observer/` (an hkit Orca panel over `.storage/harness/hook_events.jsonl`) and `specs/` (hkit's own early design specs, `contract.legacy`) stay: they are not alti-derived.
- `harness/golden/alti_efficiency_baseline.json` stays: `efficiency_eval.py` reads it (name only).
- No change to `data-ml/` (the governance ingestion stays for repos that have `harness/governance/`, such as alti; `evidence.py` keeps its `harness/skills/` pack path), to the Rust crates or to `harness.yaml`.
- No edit of historical docs that name deleted files (`docs/specs/*`, `docs/tasks/*`, `docs/reports/*`, `docs/adr/*`, `specs/*`, `PLAN_MASTER.md` history).

## 5. Verification (T02)

(1) `git ls-files | wc -l` before (414 on this branch) and after; remove the ignored `harness/scripts/__pycache__/` left in this checkout; (2) `hkit curate --digest --repo .`: Silver `source_type` counts before (`feedback_ledger` 70, `governance_doc` 5 of 723) and after (both 0), and the `laya_weights.json` `sample_size` (393) / `routing_hit_rates.json` rows (44) before and after; (3) `mise run test-all`, `mise run ci-gate` pass; (4) `hkit doctor --repo .` `ok`.

## 6. Execution Log

| Wave | Tasks | Model |
| :--- | :--- | :--- |
| 1 | T01 | `opencode/hy4-flash-free` |
| 2 | T02 (coordinator) | — |

Issues found during execution:

- T01 (`ctx_9ae936ffc12f`, `9d528b7`): as specified; 27 files deleted, the two test files edited (the retired-paths test checks `git ls-files`, carries `SPEC-H21:AC-2` and `SPEC-H22:AC-1`); RED `AssertionError: alti-era paths still tracked: harness/agent-settings.json`; root `uv run pytest -q` 58 passed.
- T02: the ignored leftovers (`harness/scripts`, `skills`, `governance` with only `__pycache__`) removed from this checkout. Section 5: (1) `git ls-files` 414 -> 387 (before the T02 docs); (2) after `hkit curate --digest --repo .` Silver has no `feedback_ledger` or `governance_doc` rows (70 and 5 before): `opencode_session` 247, `hkit_receipt` 202, `agy_session` 66, `git_commit` 63, `claude_session` 44, `pi_session` 38; `laya_weights.json` `sample_size` 393 -> 395 (new sessions since), `routing_hit_rates.json` rows 44 -> 44; (3) `mise run test-all` exit 0 (cargo 216 + 4 + 3 + 184, `test-harness` 58, data-ml 358, catalogs 11, adapters 37) and `mise run ci-gate` exit 0; (4) `hkit doctor --repo .` `ok`; `hkit verify --layer contract` PASS.
