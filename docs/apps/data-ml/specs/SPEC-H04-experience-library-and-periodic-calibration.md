---
type: Spec
id: SPEC-H04
title: Experience Library & Periodic Calibration Job (Harnessing-Level Recursion)
description: Specification for project-scoped Experience Library retention ({cue, lesson, evidence} verified inline), opt-in daily $0 Medallion/Scorecard mining, and an opt-in weekly calibration job opening at most one Draft PR with inline evidence (retiring active_candidate.json and its intel.rs reader).
rag_index: false
tags: [spec, harness2, library, medallion, reflect, periodic-job, draft-pr, opt-in]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - docs/specs/SPEC-H01-pr-scorecard-and-judge-cascade.md
  - docs/specs/SPEC-H03-recursive-propose-probe-compose.md
  - crates/hkit-cli/src/intel.rs
  - data-ml/src/hkit_data/reporting.py
updated: 2026-11-25T18:55:00Z
delivery: implemented-unverified
---

# SPEC-H04 — Experience Library & Periodic Calibration Job (`Degrau 2`)

> **Stage:** `E4` of [ARQ-H01](../../../architecture/ARQ-H01-adaptive-harness-vision.md)  
> **Depends On:** `SPEC-H01` (Scorecard), `SPEC-H02` (Surface & Evidence), `SPEC-H03` (`hkit-harness2` recursion).

---

## 1. Problem & Motivation

1. [harness/promote.py](../../../../harness/promote.py) writes `.storage/harness/improvements/active_candidate.json` (read by `crates/hkit-cli/src/intel.rs:112`), which never lands via reviewed git PRs or builds structured cross-task lessons.
2. Running heavy Probes daily wastes tokens and induces bloat. Splitting `Degrau 2` into **daily `$0` pain queuing** plus **weekly calibration (`<= 1 Draft PR`)** keeps signal high and human review effortless.

---

## 2. Opt-In Configuration (inside `.hkit/harness2.yaml` & `schemas/harness2_config.schema.json`)

```yaml
library:
  enabled: false                    # Strict opt-in
  root: ".storage/harness/library"
  scope: "by_project"               # Project-scoped only (prevents cross-repo fact leaks)
  inject_in_propose: true
schedule:
  daily_mine:
    enabled: false                  # Lightweight $0 Medallion + PR scorecard ingestion
    top_n_pain: 10
  weekly_calibrate:
    enabled: false                  # Runs SPEC-H03 over top_n_pain (capped by max_cases_per_cycle)
    cadence_days: 7
landing:                            # Renamed from "promotion" (distinct from promotion_criteria)
  mode: "report_only"               # "report_only" | "staging_branch" | "draft_pr" (NEVER auto_merge)
```

*(Note: ignoring `HKIT_AUTO_APPROVE` and `HIKIT_AUTO_APPROVE` is **unconditional** in `calibrate.py`—not a toggleable boolean.)*

---

## 3. Project-Scoped Experience Library

### 3.1 Layout & Fact Isolation
Scoped strictly **`by_project`** using `project_name` from `harness.yaml` (never mixing `alti`-specific workspace facts into other repositories):

```text
<library_root>/<project_name>/
├── INDEX.md
└── entries/<case_slug>/
    ├── harness/                    # Winning Candidate Surface snapshot
    └── EXPERIENCE.md               # Structured {cue, lesson, evidence, confidence}
```

### 3.2 Dedicated Evidence Verifier
Because `reporting.py::validate_mining_candidate` checks Silver `record_id` + verbatim quote (not `run_id` metric deltas), `E4` implements **`verify_experience_evidence`** in `library.py`:
- Verifies that every cited `run_id`, `verify` receipt hash, and OTLP metric delta exists in `.storage/` **at reflection time**;
- Applies `redact_text` (`medallion.py`) and `assert_no_protected_paths` (`SPEC-H02`);
- Rejects unverified citations before writing `EXPERIENCE.md` or rebuilding `INDEX.md`.

---

## 4. Two-Speed Periodic Cadence (`Degrau 2`)

### 4.1 Daily Light Job (`hkit-harness2 daily-mine`, `$0.00` LLM)
1. Refresh Bronze RO -> Silver -> Gold (`hkit-medallion`).
2. Read derived `.storage/judge/*.json` scorecards **directly in `calibrate.py`** (without bloating `connectors.py` or mixing derived Degrau-1 outputs into Bronze connectors).
3. Rank Top-`daily_mine.top_n_pain` painful runs / low scorecards into `.storage/harness/weekly_queue.json`. Zero probes, zero branches, zero PRs.

### 4.2 Weekly Calibration Job (`hkit-harness2 weekly-calibrate`)
1. Pop up to `max_cases_per_cycle` from `weekly_queue.json` (plus optional fixed calibration suite). If empty, exit cleanly with `KEEP_BASE`.
2. Run `SPEC-H03` (`Propose -> Probe -> Compose`).
3. To respect `HKIT_DISPATCH_DEPTH <= 1` (`hkit-revamp-composition.md:72`), `weekly-calibrate` invokes `uv run --project data-ml hkit-judge` **directly** (never via `hkit judge`).
4. If a composition wins `SPEC-H03`:
   - Add verified entry to `Library` (`INDEX.md` rebuilt);
   - Execute `landing.mode`:
     - `report_only`: write markdown report + patch under `.storage/harness/reports/`;
     - `staging_branch`: commit candidate periphery patch inside a **disposable worktree** on branch `chore/harness-weekly-YYYYMMDD` (never touching the user's active checkout!), run `Degrau 0` (`hkit verify --ratchet`) and `hkit-judge pr` (if enabled);
     - `draft_pr`: push staging branch and open **at most 1 Draft PR per week**. Because `.storage/` is gitignored, the PR body embeds an **inline auditable evidence table** (sanitized `harness.diff`, base vs composed `hkit verify` counts, OTLP `active_tokens`/`loop_warned` deltas, `EXPERIENCE.md` summary, and `Ledger` cost)—never relying on `.storage/` links.
   - `HKIT_AUTO_APPROVE` and `HIKIT_AUTO_APPROVE` (`dream.py:273`) are unconditionally ignored/rejected for `landing`; human review/merge (followed by `hkit install-user` if `skills/` changed) is mandatory.

---

## 5. Planned Files, Retires & Graduation Trigger

- **Files (`<= 6`):** `schemas/harness2_config.schema.json` (shared with `SPEC-H03`), `data-ml/src/hkit_data/library.py` (`<= 750L`), `data-ml/src/hkit_data/calibrate.py` (`<= 750L`), `data-ml/tests/test_library.py`, `data-ml/tests/test_calibrate.py`, plus planned True-Deletion cleanup in `crates/hkit-cli/src/intel.rs` (removing `active_improvement_line` reader at `:112` when `active_candidate.json` retires).
- **True Deletion / Retirements:** remove `.storage/harness/improvements/active_candidate.json` writer in `harness/promote.py`, remove `intel.rs:112` reader, and retire `harness/self_improve.py` duplicate loop once `E4` passes graduation.
- **Graduation Trigger (`E4`):**
  1. Tests verify `verify_experience_evidence` rejects fabricated `run_id`/metric claims, `HKIT_AUTO_APPROVE`/`HIKIT_AUTO_APPROVE` cannot auto-approve `draft_pr`, `staging_branch` commits only in disposable worktrees, and `report_only` leaves git clean.
  2. `>= 4` weekly cycles (or replayed Gold streams) complete with `100%` citation integrity, `<= 1` Draft PR/cycle, `0` unapproved mutations to `main`, and stable/decreasing rework pain.
