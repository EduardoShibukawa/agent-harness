---
type: Architecture
id: ARQ-H01
title: Adaptive & Judged Harness Vision (Post-Wave 8)
description: Next-horizon architecture extending agent-harness beyond Wave 8 with a three-tier cadence (local agent guards, pre-merge PR Scorecard + JEV/System-2 cascade, and offline Harness2 calibration + Experience Library), strictly opt-in via .hkit/ configs, outside hkit-core, and with write-isolated proposers.
rag_index: false
tags: [architecture, vision, opt-in, harness2, jev, judge, scorecard, dream-loop]
related:
  - docs/INDEX.md
  - VISION_AND_MVP.md
  - ARCHITECTURE.md
  - CONVENTIONS.md
  - specs/dream-loop.md
  - specs/hkit-revamp-composition.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H02-editable-surface-and-evidence.md
  - docs/specs/SPEC-H03-recursive-propose-probe-compose.md
  - docs/specs/SPEC-H04-experience-library-and-periodic-calibration.md
updated: 2026-11-25T18:55:00Z
---

# ARQ-H01 — Adaptive & Judged Harness Vision (Post-Wave 8)

> **Core Thesis:** Keep `crates/hkit-core/` untouched as the offline, deterministic, fail-closed execution floor (`Degrau 0`), and keep `crates/hkit-cli/` untouched except for one planned True-Deletion cleanup in `E4` (`intel.rs` reader of retired `active_candidate.json`). Layer **opt-in** PR evaluation (`Degrau 1`) and offline recursive harness calibration (`Degrau 2`) inside `data-ml/src/hkit_data/` behind `hkit-judge` and `hkit-harness2`, configured by `.hkit/*.yaml`, with **proposers strictly write-isolated** (matching the `architect` invariant of [specs/dream-loop.md](../../specs/dream-loop.md)).

---

## 1. Motivation & Consolidation (True Deletion)

[VISION_AND_MVP.md](../../VISION_AND_MVP.md) and the `r5` hardening ([2026-11-25 report](../reports/2026-11-25-hkit-loop-guard-and-gate-hardening.md)) proved that deterministic execution guards (`loop_guard`, exact `session.compaction.*` tracking, `experimental.idle`, `verify_rules`, `post_checks`, `blake3` receipts) deliver `4/4 PASS` and `-82.3%` active token reduction.

Two gaps remain, and existing self-improvement code is fragmented:
1. **Artifact / PR Evaluation Gap:** `hkit verify` is binary (`PASS`/`FAIL`), and `score_report` ([reporting.py](../../data-ml/src/hkit_data/reporting.py)) runs only at `EpicReport` level. Individual PRs lack a unified Scorecard and an affordable way to screen diffs before calling frontier cross-model System-2 reviewers (`G0/G1/G2`).
2. **Fragmented Self-Improvement Gap:** [harness/self_improve.py](../../harness/self_improve.py), [harness/ab_test.py](../../harness/ab_test.py), and [harness/promote.py](../../harness/promote.py) only prepend `<= 240`-char prompt snippets over 5 read-only tasks (`build_spec_modifier` leaves `config` as pass-through), write `active_candidate.json` (read by `crates/hkit-cli/src/intel.rs:112`), and live under legacy `harness/` (whose root `pyproject.toml` lacks `hkit-data`). Meanwhile, `mise.toml` explicitly states *"No Makefile by design"* (`harness.mk` remains as historical reference only), and `harness/hooks/` holds a legacy Orca trusted-worker plugin (`orca-plugin.json` + `src/`) and `Makefile`-based git-hook TS scripts.

**Consolidation Rule (`CONVENTIONS.md` A6 True Deletion):** All new `E1–E4` modules live inside **`data-ml/src/hkit_data/`** (reusing `medallion.py` redaction and `reporting.py` scoring) behind `hkit-judge` and `hkit-harness2`. As `E1–E4` land, dead `harness/hooks/` (+ dependent legacy tests), `ab_test.py`'s `build_spec_modifier`, scalar `diagnose.py`, `active_candidate.json` (including its `intel.rs:112` reader in `E4`), and duplicate `self_improve.py` loop are explicitly retired. `ARCHITECTURE.md` and `CLAUDE.md` (`<= 80L`) are updated to reflect the new layout (`CONVENTIONS.md` B9/B10).

---

## 2. Three-Tier Operational Cadence

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│ DEGRAU 0 — AGENT HOOKS & LOCAL COMMIT/VERIFY (Default ON, $0.00, Rust Core)  │
│  • PreToolUse / PostToolUse / experimental.idle + HG-COMMIT / HG-DONE gates  │
│  • loop_guard, compaction decay, hints AST, post_checks, verify_rules        │
│  • hkit verify --diff --ratchet --layer all -> EvidenceReceipt (blake3)      │
└───────────────────────────────────────┬──────────────────────────────────────┘
                                        │ mise run judge / CI pre-merge
                                        ▼
┌──────────────────────────────────────────────────────────────────────────────┐
│ DEGRAU 1 — PRE-MERGE / PR (`uv run --project data-ml hkit-judge`, Opt-In)    │
│  1. Deterministic CI verification (hkit verify seeded with base slop/diff)   │
│  2. PR Scorecard ($0 deterministic pillars = 1.0 weight when AI off)         │
│  3. Judge Cascade (OPT-IN via base-commit .hkit/judge.yaml):                 │
│     • JEV System-1 (Noul/Choice/Score, ~150ms) when enabled                  │
│     • Conf < τ OR risk_paths / large diff -> Escalate System-2 (G0/G1/G2)    │
│  • Starts in enforcement: "advisory" before ever becoming "blocking"         │
└───────────────────────────────────────┬──────────────────────────────────────┘
                                        │ merged PRs + OTLP + Gold Medallion
                                        ▼
┌──────────────────────────────────────────────────────────────────────────────┐
│ DEGRAU 2 — PERIODIC OUTER LOOP (`hkit-harness2`, Strict Opt-In)              │
│  • Daily light job (opt-in, $0 LLM): Medallion refresh + top-N pain queue    │
│  • Weekly calibration job (opt-in, k=1 default, disposable git worktrees):   │
│     Evidence context/ -> Write-Isolated Propose(INV, DOM) ->                 │
│     Base-Locked Probe (diff-checked & restored base rules!) ->               │
│     Compose (or KEEP_BASE) -> Experience Library -> <= 1 Draft PR / week     │
└──────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Non-Negotiable Safety & Opt-In Contract

1. **Zero Changes to `crates/hkit-core/`:** Opt-in configs live in **`.hkit/judge.yaml`** and **`.hkit/harness2.yaml`** (consistent with `.hkit/bots/` and `.hkit/ab_tasks.txt`, validated fail-closed with Draft 2020-12 JSON Schemas in Python). `harness.yaml` stays strict (`deny_unknown_fields` in `crates/hkit-core/src/config.rs`).
2. **Proposer Write-Isolation & Base-Locked Probe:** Proposers (`INV`, `DOM`, `Composer`) **never** edit active repo files, active `harness.yaml`, `.hkit/*.yaml`, `crates/**`, `scripts/`, tests, grader skills (`review`, `verify`, `release`), or judge pools (`arch_reviewer`, `vision_judge`, `exclude_families`). They emit versioned snapshots (`versions/<id>/`) containing only allowlisted periphery files (`skills/{orchestrate,reflect}/SKILL.md`, `templates/worker_brief.md`, optional field-level `routing_patch.yaml` for worker pools, and advisory `proposed_verify_rules.yaml`). During `Probe`, any rollout `git diff` touching protected harness/grader/test paths is disqualified, and `base` `verify_rules`/`post_checks` are restored before `hkit verify`.
3. **Opt-In by Absence / Default Off:** If `.hkit/judge.yaml` or `.hkit/harness2.yaml` is absent (or `enabled: false`), `$0` external API cost and `0ms` overhead occur. `E1` loads `.hkit/judge.yaml` from the **base commit** (`git show <base_sha>:.hkit/judge.yaml`) so a PR cannot disable its own judge.
4. **Advisory Before Blocking:** New `pre-merge` judges start in `enforcement: "advisory"` until $\tau$ and false-positive rate are calibrated.
5. **Human-Gated Landing:** Degrau 2 defaults to `report_only`; `staging_branch` commits in a worktree and `draft_pr` are opt-in and **never** `auto_merge` (`HKIT_AUTO_APPROVE` and `HIKIT_AUTO_APPROVE` are unconditionally ignored).

---

## 4. Horizon Stages (`E1 → E4`) & Graduation Triggers

| Stage | Spec | What Exists for Real | Explicit Non-Goals | Objective Graduation Trigger |
|---|---|---|---|---|
| **E1** *(PR Scorecard & Judge Cascade)* | [SPEC-H01](../apps/data-ml/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md) | `hkit-judge` in `data-ml/` + `.hkit/judge.yaml` (base-loaded) + `$0` PR Scorecard (deterministic weight `1.0` when AI off) + opt-in JEV $\to$ System-2 (`G0/G1/G2`) cascade via `mise run judge` / CI. | Zero edits to `hkit-core`; zero coupling to `harness/hooks/pre-merge.ts`; no unimplemented `worker_done` hook; no JEV replacing unit tests. | `>= 20` real PRs/slices scored in `advisory` mode; JEV offline fallback verified; System-1 vs System-2 agreement measured before `blocking`. |
| **E2** *(Candidate Surface & Evidence)* | [SPEC-H02](../apps/data-ml/specs/SPEC-H02-editable-surface-and-evidence.md) | `surface.py` + `evidence.py` in `data-ml/` rendering full redacted trajectories (`obs_trunc >= 10k`) + strict write-isolated candidate surface (`orchestrate`/`reflect` skills, `worker_brief.md` capped, field-level `routing_patch.yaml`, advisory `proposed_verify_rules.yaml`). | Zero `scripts/` execution surface; zero edits to `harness.yaml`, `.hkit/*.yaml`, `crates/`, `skills/{review,verify,release}`, `arch_reviewer`/`vision_judge`. | `100%` rejection of unsafe/core/grader-skill/bloat/self-grading candidates in negative tests; `0` secret/Bronze leaks in rendered `context/`. |
| **E3** *(Recursive Propose-Probe-Compose)* | [SPEC-H03](../apps/data-ml/specs/SPEC-H03-recursive-propose-probe-compose.md) | `hkit-harness2` offline loop (`Propose(INV, DOM) -> Probe -> Compose` + `KEEP_BASE`) in `git worktree add --detach` + sandbox `HOME` skills + explicit `hkit run wrap` tracing, over Top-N integer Gold pain cases, retiring `build_spec_modifier` & `diagnose.py`. | No online $4k+3k$ per-task recursion; no judge dependency on uncalibrated E1 (`KEEP_BASE` wins ties); no paid tier/USD regression. | `>= 3` real pain cases resolved or cleanly returned as `KEEP_BASE` with `0` leftover worktrees, `0` self-grading diffs, and intact OTLP traces. |
| **E4** *(Experience Library & Periodic Job)* | [SPEC-H04](../apps/data-ml/specs/SPEC-H04-experience-library-and-periodic-calibration.md) | Verifiable `Experience` records (`{cue, lesson, evidence}`) scoped `by_project` + daily `$0` pain queue + weekly job opening `<= 1` `draft_pr` with inline evidence, retiring `active_candidate.json` (+ `intel.rs:112` reader) and `self_improve.py` loop. | No daily PR spam; no cross-project `alti` fact leakage; no reliance on gitignored `.storage/` links in PRs; no `HKIT_AUTO_APPROVE`/`HIKIT_AUTO_APPROVE`. | `>= 4` weekly calibration cycles (or replayed streams) with `100%` verified evidence, `<= 1` Draft PR/cycle, and stable/decreasing rework pain. |

---

## 5. Leaf-Task Execution DAG (`opencode` / `cent-ai/hy4-flash-free`)

Every slice below is sized for a single fresh Orca leaf context (`<= 5` disjoint files, `<= 48k` active tokens, target `<= 550L`/file) and dispatched via `--environment local --agent opencode --model cent-ai/hy4-flash-free` (`--worktree new-child --name hkit-<id>` for parallel waves).

```mermaid
flowchart TD
  E1T01["E1-T01: Judge Schemas, Config & $0 Scorecard"] --> E1T02["E1-T02: JEV + System-2 Cascade"]
  E2T01["E2-T01: SurfaceSpec & Validator"] --> E2T02["E2-T02: EvidenceBuilder & Renderer"]
  E1T02 --> E1T03["E1-T03: mise [tasks.judge] & Retire harness/hooks"]
  E1T01 --> E3T01["E3-T01: harness2 Schema & Worktree Probe"]
  E2T01 --> E3T01
  E2T02 --> E3T02["E3-T02: Recursion (INV/DOM/Compose) & Ledger"]
  E3T01 --> E3T02
  E3T02 --> E3T03["E3-T03: Retire build_spec_modifier & diagnose.py"]
  E2T02 --> E4T01["E4-T01: Experience Library & Verifier"]
  E3T02 --> E4T01
  E1T02 --> E4T02["E4-T02: Calibrate Job (daily-mine / weekly / landing)"]
  E4T01 --> E4T02
  E1T03 --> E4T03["E4-T03: Retire intel.rs:112, active_candidate & Map Sync"]
  E3T03 --> E4T03
  E4T02 --> E4T03
```

| ID | Stage | Scope (Disjoint Files, `<= 5`) | Deps | Targeted Acceptance Check |
|---|---|---|---|---|
| **E1-T01** | `E1` | Add `pyyaml>=6.0` + `hkit-judge` entrypoint in `data-ml/pyproject.toml`; add `schemas/judge_config.schema.json`, `schemas/pr_scorecard.schema.json` (`$ref` `task_report`); implement base-commit `.hkit/judge.yaml` loader, `stdin=DEVNULL` `hkit hook stop` (`HG-STOP-OK`) check & `$0` scorecard (`0.55+0.45`) in `data-ml/src/hkit_data/judge.py` + `data-ml/tests/test_judge.py` | — | `cd data-ml && uv run ruff check src/hkit_data/judge.py tests/test_judge.py && uv run pytest tests/test_judge.py -q` |
| **E2-T01** | `E2` | Implement `data-ml/src/hkit_data/surface.py` (`SurfaceSpec`, `skills/{orchestrate,reflect}` only, capped `worker_brief.md`, field-level `routing_patch.yaml` within `--free-only`, banned tokens incl. `HIKIT_AUTO_APPROVE`) + `data-ml/tests/test_surface.py` | — | `cd data-ml && uv run ruff check src/hkit_data/surface.py tests/test_surface.py && uv run pytest tests/test_surface.py -q` |
| **E1-T02** | `E1` | Implement `data-ml/src/hkit_data/judge_cascade.py` (JEV System-1 HTTP client, `api_key_env`, $\tau$ escalation, `risk_paths`, `hkit route` System-2 `G0/G1/G2` fallback, blind `compare`, offline degradation) + `data-ml/tests/test_judge_cascade.py` (wire into `judge.py` only if needed via minimal import, or dispatch entry directly) | `E1-T01` | `cd data-ml && uv run ruff check src/hkit_data/judge*.py tests/test_judge*.py && uv run pytest tests/test_judge*.py -q` |
| **E2-T02** | `E2` | Implement `data-ml/src/hkit_data/evidence.py` (`EvidenceBuilder`, `[ACTION]/[OBSERVATION]/[ERROR]` renderer with `obs_trunc >= 10k`, `redact_text` reuse from `medallion.py`, `pool/` writer, `assert_no_protected_paths`, `EVIDENCE_BOUNDARY`) + `data-ml/tests/test_evidence.py` | `E2-T01` | `cd data-ml && uv run ruff check src/hkit_data/evidence.py tests/test_evidence.py && uv run pytest tests/test_evidence.py -q` |
| **E1-T03** | `E1` | Add `[tasks.judge]` (`uv run --project data-ml hkit-judge pr --repo .`, `advisory` local) in `mise.toml`; delete legacy `harness/hooks/` and update `harness/tests/test_harness_install.py` + `harness/tests/test_harness_contract.py` | `E1-T02` | `uv run pytest harness/tests/test_harness_install.py harness/tests/test_harness_contract.py -q` |
| **E3-T01** | `E3` | Add `schemas/harness2_config.schema.json` + `hkit-harness2` entrypoint in `data-ml/pyproject.toml`; implement `data-ml/src/hkit_data/worktree_probe.py` (`git worktree --detach`, per-label `sccache`, `--update-ratchet`, `hkit attach`, external `$HOME` + `HKIT_BREW_BIN_DIR` `install-user`, candidate skills last, snapshot commit + adapter `blake3` hashes, `hkit run wrap` unset `HKIT_NO_WRAP`, untracked/diff/`hook_events.jsonl` tamper check) + `data-ml/tests/test_worktree_probe.py` | `E1-T01, E2-T01` | `cd data-ml && uv run ruff check src/hkit_data/worktree_probe.py tests/test_worktree_probe.py && uv run pytest tests/test_worktree_probe.py -q` |
| **E3-T02** | `E3` | Implement `data-ml/src/hkit_data/recursion.py` (Top-N integer `pain_score` selector, write-isolated `INV`/`DOM`/`Composer`, `Ledger` token+USD caps, `--free-only` cost/tier check, `KEEP_BASE` ties, CLI `hkit-harness2`) + `data-ml/tests/test_recursion.py` | `E2-T02, E3-T01` | `cd data-ml && uv run ruff check src/hkit_data/recursion.py tests/test_recursion.py && uv run pytest tests/test_recursion.py -q` |
| **E3-T03** | `E3` | Remove `build_spec_modifier` from `harness/ab_test.py` (+ `:210-213` assertions in `harness/tests/test_self_improve.py`) and delete scalar `harness/diagnose.py` | `E3-T02` | `mise run test-harness` |
| **E4-T01** | `E4` | Implement `data-ml/src/hkit_data/library.py` (`by_project` `Library`, `{cue, lesson, evidence, confidence}`, `verify_experience_evidence`, `INDEX.md`) + `data-ml/tests/test_library.py` | `E2-T02, E3-T02` | `cd data-ml && uv run ruff check src/hkit_data/library.py tests/test_library.py && uv run pytest tests/test_library.py -q` |
| **E4-T02** | `E4` | Implement `data-ml/src/hkit_data/calibrate.py` (`daily_mine` reading `.storage/judge/*.json` + `hkit-medallion`, `weekly_calibrate` calling `hkit-judge` directly, `landing` `report_only\|staging_branch\|draft_pr` with inline PR evidence, unconditional ignore of `HKIT_AUTO_APPROVE`/`HIKIT_AUTO_APPROVE`) + `data-ml/tests/test_calibrate.py` | `E1-T02, E4-T01` | `cd data-ml && uv run ruff check src/hkit_data/calibrate.py tests/test_calibrate.py && uv run pytest tests/test_calibrate.py -q` |
| **E4-T03** | `E4` | Delete `active_improvement_line` reader in `crates/hkit-cli/src/intel.rs:112`, retire `active_candidate.json` writer in `harness/promote.py` + hourly loop in `harness/self_improve.py`, and update `ARCHITECTURE.md` & `CLAUDE.md` (`<= 80L`) | `E1-T03, E3-T03, E4-T02` | `mise run lint && mise run test-all && hkit verify --diff --ratchet --layer all` |

---

## 6. Post-`E4` Extension (`E5`): Project-Evolving Skills & Stateless Progressive MCP

Once `E1–E4` establish deterministic per-project calibration, `agent-harness` cleanly separates **portable execution floor** from **project-specific workflow evolution** (`VISION_AND_MVP.md` `E5`, [ADR-H06](../adr/ADR-H06-progressive-project-skills-mcp.md), [SPEC-H36](../apps/hkit/specs/SPEC-H36-project-skill-calibration-and-mcp.md), [SPEC-H35](../apps/hkit/specs/SPEC-H35-egd-judicious-and-deconfounded-probe.md)):

1. **`hkit` Stays the Portable Base (`Degrau 0`):** Rust hooks (`Pre/Post/Stop`), `loop_guard`, `hkit verify --diff`, `blake3` `EvidenceReceipt`, `packs/*.json`, and immutable grader skills (`review`, `verify`, `release`) remain synchronous, deterministic CLI/hook code with zero MCP dependency and zero per-project edits in `crates/hkit-cli/src/skills.rs`.
2. **Each Project Evolves Its Own Skills Offline (`Degrau 2`):** `E4` (`calibrate.py` + `worktree_probe.py` + `library.py`) mines per-project pain (`$0` Gold + `hkit-judge`), optimizes candidate workflow skills (such as `egd_judicious` boundaries + bounded fuzzing tuned to the project's stack), verifies receipts, and lands them **only via human-reviewed `draft_pr`** into git-tracked `.hkit/skills/<slug>/SKILL.md` (never runtime LLM synthesis, never unreviewed `.storage/` prompt injection).
3. **Stateless Progressive MCP + CLI Delivery (`data-ml/`):** `hkit-mcp` (aligned with the `2026-07-28` stateless MCP spec) exposes **strictly 2 meta-tools** (`hkit_discover_skills` and `hkit_load_skill`, fixed `<= 400` turn-1 tokens across all 4 hosts, explicit `repo` per request for parallel Orca worktree isolation) with CLI parity (`hkit-skills`), enforcing `surface.validate_tree` + `redact_text` + `(skill, blake3)` provenance logging.
