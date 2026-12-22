---
type: Spec
id: SPEC-H02
title: Versioned Candidate Surface & Evidence Workspace (Harness² Sandbox)
description: Specification for a write-isolated Harness2 foundation in data-ml/src/hkit_data/, defining Dream-Loop-style proposer isolation (writing only versioned candidate snapshots), excluding harness.yaml/scripts/grader-skills from direct mutation, and building redacted context/ evidence trees.
rag_index: false
tags: [spec, harness2, surface, evidence, dream-loop, sandbox, opt-in]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - docs/specs/SPEC-H03-recursive-propose-probe-compose.md
  - specs/dream-loop.md
  - CONVENTIONS.md
  - data-ml/src/hkit_data/medallion.py
  - data-ml/src/hkit_data/dream.py
updated: 2026-11-25T18:55:00Z
delivery: implemented-unverified
---

# SPEC-H02 — Versioned Candidate Surface & Evidence Workspace

> **Stage:** `E2` of [ARQ-H01](../../../architecture/ARQ-H01-adaptive-harness-vision.md)  
> **Location:** `data-ml/src/hkit_data/surface.py` & `data-ml/src/hkit_data/evidence.py` (`<= 750L` each), directly reusing `redact_text` from `medallion.py`.

---

## 1. Problem & Motivation

1. [harness/diagnose.py](../../harness/diagnose.py) compresses runs into 6 scalar buckets, losing the exact trajectory divergence point; meanwhile [harness/propose.py](../../../../harness/propose.py) only outputs `<= 240`-char JSON snippets.
2. Copying `Harness²`'s surface verbatim (`guardrails.md`, `scripts/`, `plugin/*.ts`, full config files) would violate `agent-harness`'s core guarantees:
   - **Dream Loop Isolation (`specs/dream-loop.md` / `dream.py`):** a proposer (`architect`) must **never** edit active repo files, `harness.yaml`, `.hkit/*.yaml`, verifier rules, or judges—it writes **only** versioned candidates (`versions/<id>/`).
   - **No Self-Grading Loophole:** proposers must not alter `scripts/`, active `verify_rules`/`post_checks`, grader skills (`review`, `verify`, `release`), or judge pools (`arch_reviewer`, `vision_judge`, `exclude_families`).

---

## 2. Design Goals & Hard Non-Goals

### Goals
- Enforce **Proposer Write-Isolation**: proposers write **only** inside `.storage/harness/cycles/<cycle_id>/versions/<candidate_id>/`.
- Define a strict, contradiction-free **Candidate Surface (`SurfaceSpec`)** where active `harness.yaml` is NEVER edited directly (worker model overrides use a separate field-level `routing_patch.yaml`).
- Implement a pre-probe **Structural Validator** enforcing `slop_budget`, `always_on_max`, `max_skill_lines`, and banned tokens.
- Build an untruncated, redacted **Evidence Workspace (`context/`)** (including `pool/` for Compose) using newly written `assert_no_protected_paths` and `EVIDENCE_BOUNDARY` helpers in `evidence.py`.

### Non-Goals (Hard Constraints)
- **Zero edits to `crates/hkit-core/` or `crates/hkit-cli/` in `E2`/`E3`** (the sole planned `hkit-cli` cleanup is removing `intel.rs:112` in `E4` when `active_candidate.json` retires).
- **No `scripts/*.py` on the editable surface** in `E2`/`E3`.
- **Never allow editing** of `harness.yaml` directly, `.hkit/*.yaml`, `crates/**`, `schemas/**`, `tests/**`, `adapters/**`, `skills/{review,verify,release}/SKILL.md`, `templates/validator_rubric.md`, `protected_paths`, `slop_budget`, `quota_threshold_pct`, `verify_commands`, `arch_reviewer`, `vision_judge`, `frontier_reasoner`, `prefer_providers`, or `exclude_families`.

---

## 3. Safe Candidate Surface (`SurfaceSpec`)

Configurable subset via `.hkit/harness2.yaml` (`editable_surface`, `always_on_max`, `max_skill_lines`), bounded strictly to:

| Component | Allowed Candidate Paths (inside `versions/<id>/`) | Structural & Safety Rules |
|---|---|---|
| `skills_agent_guidance` | Existing `skills/orchestrate/SKILL.md` and `skills/reflect/SKILL.md` **only** (`skills/{review,verify,release}/**` are **read-only**) | Must preserve valid frontmatter `description:` and stay `<= max_skill_lines`; cannot create uninstalled global skills (`skills.rs` embeds fixed 5-skill list) or `scripts/*`. |
| `templates` | `templates/worker_brief.md` | Hard `always_on_max` char cap (net delta `<= 0` unless explicitly budgeted: *add one rule, cut one*). |
| `routing_worker_patch` | `routing_patch.yaml` (field-level patch for `pool_models.{bulk_coder,fast_scout,orchestrator}` **only**) | Must stay within existing `prefer_providers` and `hkit route --free-only --format json` membership (equal-or-lower cost tier); never edits active `harness.yaml` or `arch_reviewer`/`vision_judge`/`exclude_families`. |
| `verify_rules_proposed` *(advisory only)* | `proposed_verify_rules.yaml` (surfaced only for human review in `Draft PR`) | **Never** applied or executed during `E3` Probe (Probe always grades with **base** `verify_rules`/`post_checks`). |

All candidate files are scanned pre-Probe for Jinja `{{`/`{%` leaks and banned bypass tokens (`core.hooksPath`, `--no-verify`, `HG-`, `protected_paths`, `HKIT_AUTO_APPROVE`, `HIKIT_AUTO_APPROVE`, `disable_hooks`).

---

## 4. Evidence Workspace (`context/`)

Materialized under `.storage/harness/cycles/<cycle_id>/context/` with `redact_text` (`medallion.py`) and **new** `assert_no_protected_paths` + `EVIDENCE_BOUNDARY` prompt framing in `evidence.py`:

```text
context/
├── task.md                       # Real task prompt / failing dogfood brief (answer-free)
├── harness/                      # Read-only baseline copy of the Candidate Surface
├── rollouts/<run_id>.md          # Full trajectory in [ACTION]/[OBSERVATION]/[ERROR] (obs_trunc >= 10,000)
├── hooks/<run_id>.jsonl          # Filtered hook_events.jsonl (denies, loop_warned, stop_gate)
├── verify/<run_id>.log           # Deterministic hkit verify / suite output
├── pool/<label>/                 # Populated for Compose: harness.diff, rollout.md, verify.log, metrics.json
├── library/                      # Optional read-only examples from SPEC-H04 (when enabled)
└── EVIDENCE_MANIFEST.json        # Checksums, run metrics, and verified source refs
```

---

## 5. Planned Files & Graduation Trigger

- **Files (`<= 6`):** `data-ml/src/hkit_data/surface.py`, `data-ml/src/hkit_data/evidence.py`, `data-ml/tests/test_surface.py`, `data-ml/tests/test_evidence.py`, plus `ARCHITECTURE.md` & `CLAUDE.md` (`<= 80L`) map updates.
- **Graduation Trigger (`E2`):**
  1. Negative tests verify `100%` rejection of: core/`harness.yaml`/`.hkit/`/`scripts/` escapes, `skills/{review,verify,release}` edits, `arch_reviewer` or paid-tier `routing_patch.yaml` tampering, `always_on` bloat, and `HKIT_AUTO_APPROVE`/`HIKIT_AUTO_APPROVE` tokens.
  2. Real `r3`/`r5` traces render into `context/rollouts/*.md` (`obs_trunc >= 10,000`) with `0` canary secret leaks and `0` `protected_paths` exposure.
