---
type: Spec
id: SPEC-H01
title: PR Scorecard & Judge Cascade (Degrau 1 — Mise / CI)
description: Specification for the opt-in hkit-judge plugin in data-ml/ configured via base-commit .hkit/judge.yaml (zero hkit-core changes), combining a $0 deterministic PR Scorecard with an optional JEV-as-a-Judge (System-1) to Cross-Model Validator (System-2 G0/G1/G2) cascade.
rag_index: false
tags: [spec, judge, jev, scorecard, mise, ci, opt-in]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - schemas/task_report.schema.json
  - schemas/validation_verdict.schema.json
  - templates/validator_rubric.md
  - data-ml/src/hkit_data/reporting.py
  - data-ml/src/hkit_data/vision_judge.py
  - specs/hkit-revamp-composition.md
updated: 2026-11-25T18:55:00Z
delivery: implemented-unverified
---

# SPEC-H01 — PR Scorecard & Judge Cascade (`Degrau 1`)

> **Stage:** `E1` of [ARQ-H01](../../../architecture/ARQ-H01-adaptive-harness-vision.md)  
> **Location & Dispatch:** Lives in `data-ml/src/hkit_data/judge.py` (`<= 750L`), exposed as `hkit-judge` in `data-ml/pyproject.toml` and wired into `mise.toml` as `[tasks.judge] run = "uv run --project data-ml hkit-judge pr --repo ."` for local/`advisory` runs (note: `hkit <plugin>` `uv` fallback in `main.rs:380-398` applies only to `dream`, so `mise` invokes `uv run --project data-ml hkit-judge` directly; never an agent hook, never `harness/hooks/pre-merge.ts`). For CI and any repo with `enforcement: "blocking"`, `hkit-judge` MUST execute from a `<base_sha>` worktree (`uv run --project <base_wt>/data-ml hkit-judge pr --repo <head> --base <base_sha>`).

---

## 1. Problem & Motivation

1. `Degrau 0` (`hkit hook` + `HG-COMMIT-NO-RECEIPT`/`HG-DONE-NO-RECEIPT` + `hkit verify --diff --ratchet`) enforces binary checks, while [reporting.py](../../../../data-ml/src/hkit_data/reporting.py) scores only `EpicReport`s. PRs lack a consistent per-PR scorecard.
2. Calling a frontier cross-model System-2 reviewer ([validator_rubric.md](../../../../templates/validator_rubric.md) `G0/G1/G2`) on every slice is slow and expensive. A calibrated System-1 decision model (`JEV-as-a-Judge`, `Noul`/`Choice`/`Score`) screens routine scope/groundedness/slop signals cheaply (~`150ms`) and escalates to System-2 only when confidence `< τ` or mandatory risk paths are touched.

---

## 2. Design Goals & Hard Non-Goals

### Goals
- Zero modifications to `crates/hkit-core/` or `harness.yaml` (`P0-1` avoided via `.hkit/judge.yaml`).
- **Tamper-resistant execution & config loading:** execute `hkit-judge` and load `.hkit/judge.yaml` from a **`<base_sha>` worktree** (`uv run --project <base_wt>/data-ml hkit-judge pr --repo <head> --base <base_sha>` + `git show <base_sha>:.hkit/judge.yaml`) so a PR cannot disable or patch its own judge (mandatory before any repo enables `enforcement: "blocking"`).
- Deliver a `$0.00` deterministic **PR Scorecard** where deterministic pillars sum to `1.0` weight when AI judges are off (enabling up to `100` / `Grade A` in `score_report`, without requiring OTLP traces on human/CI PRs).
- Provide an opt-in **Judge Cascade** (`Degrau 0 -> JEV System-1 -> System-2 G0/G1/G2`), starting in `enforcement: "advisory"`.

### Non-Goals (Hard Constraints)
- **Zero network/LLM calls in `crates/hkit-core/`, `hkit hook`, or `hkit verify`.**
- **Never couple to `harness/hooks/pre-merge.ts`** (dead `alti` script) and **do not claim an unimplemented Orca `worker_done` hook** (`hkit-judge` runs via `mise run judge`, CI, or manual/coordinator pre-merge invocation).
- **Never replace deterministic checks** (compilers, unit tests, `verify/2`, `slop_ratchet`) with JEV or LLM judges.
- **Never touch `src/copilot/jev.py`**.

---

## 3. Opt-In Configuration (`.hkit/judge.yaml` & `schemas/judge_config.schema.json`)

If `<base_sha>:.hkit/judge.yaml` does not exist (or `enabled: false`), `hkit-judge` exits `0` immediately with `judge_path: "disabled"` and `$0.00` spent. Validated fail-closed (`exit 2`) against `schemas/judge_config.schema.json` (`additionalProperties: false`):

```yaml
version: 1
enabled: false                    # Top-level opt-in switch
scorecard:
  enabled: false                  # $0 deterministic scorecard
  pass_threshold: 80.0
jev:
  enabled: false                  # Strict opt-in System-1
  endpoint: ""                    # Loopback allowed without key; remote requires api_key_env
  api_key_env: "JEV_API_KEY"      # Env var name only; NEVER store secrets in YAML
  model: ""
  timeout_ms: 5000
  confidence_threshold: 0.85      # τ: escalate if min(conf) < τ
  on_offline: "skip"              # "skip" | "escalate"
  questions:
    - { id: "in_scope", kind: "noul" }
    - { id: "claim_matches_diff", kind: "noul" }
    - { id: "anti_slop_risk", kind: "noul" }
    - { id: "artifact_clarity", kind: "score" }
system2:
  enabled: false                  # Strict opt-in cross-model G0/G1/G2 validator
  pool: "arch_reviewer"           # Restricted to hkit route PoolArg enum
  trigger: "escalated_only"       # "manual" | "escalated_only" | "risk_paths" | "always"
  risk_paths:                     # Mandatory security/grader risk paths (always included)
    - "crates/hkit-core/**"
    - "crates/hkit-cli/**"
    - "schemas/**"
    - "harness.yaml"
    - "mise.toml"
    - "data-ml/**"
    - "adapters/**"
    - ".hkit/**"
    - "skills/**"
    - "templates/**"
  diff_files_escalate_gt: 8
  require_distinct_family: true
  enforcement: "advisory"         # "advisory" | "blocking"
```

---

## 4. Technical Design

### 4.1 Clean-Checkout Verification & Strict Receipt Validation
1. **Clean CI Scope:** In a fresh checkout, `.storage/` is gitignored and `collect_changed_paths` (`util.rs:115-136`) sees zero uncommitted changes (causing `--diff` to skip path-scoped `verify_rules` like `data-ml/**` and leaving `slop-baseline.json` unseeded). Therefore, CI / `mise run judge` prepares a disposable checkout/worktree where it: (a) generates `.storage/slop-baseline.json` by running `hkit verify --update-ratchet` on a `<base_sha>` checkout (or copying a verified clean parent `.storage/slop-baseline.json`), and (b) runs `git reset --soft <base_sha>` before `hkit verify` (handling `docs`-only diffs where `--diff` reports `"no stack changed"`). CI runs `hkit-judge` from the `<base_sha>` worktree (`uv run --project <base_wt>/data-ml hkit-judge pr --repo <head> --base <base_sha>`).
2. **Strict Receipt Check (No Exit-0 Fail-Open):** `hkit-judge` invokes `hkit hook stop --repo <repo>` with **`stdin=subprocess.DEVNULL`** (preventing host payload inheritance into retry-capped `HG-STOP-UNSATISFIED`) and inspects the JSON **`rule_id == "HG-STOP-OK"`** (never trusting exit code `0` alone).
3. If `rule_id != "HG-STOP-OK"`, hard gate `P0` is `FAIL` immediately with zero JEV/System-2 calls.

### 4.2 Deterministic `$0` Pillars (`1.0` Weight When AI Off)
To align with `reporting.py::score_report` (`evidence_coverage >= 0.80`):
- **When AI review (`jev` & `system2`) is disabled or `skipped_offline`:** omit the semantic pillar entirely and pass only the two deterministic pillars (`verification_and_layers` weight `0.55` + `slop_and_budget_discipline` weight `0.45` = `1.0` total weight, `evidence_coverage = 1.0`, max score `100` / `Grade A`).
- **When AI review produces a verdict:** split weights `0.45 + 0.35 + 0.20 = 1.0`.
- **`slop_and_budget_discipline` uses deterministic repo facts only** (`slop_ratchet`, `max_file_lines <= 750`, diff bounds)—optional OTLP telemetry (`loop_warned`, `compactions`) enriches notes when present without causing `INCOMPLETE/D` on human/CI PRs.

### 4.3 Cascade Execution & Schema Reuse
1. **Tier 1 (JEV System-1, if `jev.enabled`):** evaluates bounded, redacted `(brief, git diff, receipt summary)`. Escalates to Tier 2 if `min(confidence) < τ`, `anti_slop_risk` flags, diff hits `risk_paths` / `> diff_files_escalate_gt`, or `on_offline == "escalate"`.
2. **Tier 2 (System-2 Validator, if `system2.enabled` and triggered):** accepts optional `--implementer-family`; if known, calls `hkit route --pool <pool> --exclude-family <family> --format json` (otherwise omits `--exclude-family`). Emits `ValidationVerdict` (`schemas/validation_verdict.schema.json`) using [validator_rubric.md](../../../../templates/validator_rubric.md).
3. **Output Contract (`schemas/pr_scorecard.schema.json`):** `$ref`s `task_report.schema.json` for shared `verdict`/`effective_score`/`grade`/`score_interval`/`evidence_coverage`/`hard_gates`/`pillars` fields (CONVENTIONS B2), adds `judge_path` (`"disabled" | "deterministic_only" | "jev_confident" | "escalated_system2" | "skipped_offline"`), `enforcement`, `jev_summary`, and `validation_verdict`, and persists under `.storage/judge/<git_sha>_<base_sha>_<tree_hash_prefix>.json`.

---

## 5. Planned Files & Graduation Trigger

- **Files (`<= 8`):** `schemas/judge_config.schema.json`, `schemas/pr_scorecard.schema.json`, `data-ml/src/hkit_data/judge.py` (`<= 750L`), `data-ml/pyproject.toml` (`hkit-judge` entrypoint), `data-ml/tests/test_judge.py`, `mise.toml` (`[tasks.judge]`), plus `ARCHITECTURE.md` & `CLAUDE.md` (`<= 80L`) map updates. *(True Deletion follow-up: remove legacy `harness/hooks/` and update `test_harness_install.py` / `test_harness_contract.py`.)*
- **Graduation Trigger (`E1`):**
  1. Tests verify `0` network calls when `.hkit/judge.yaml` is absent/disabled, fail-closed `exit 2` on invalid config, base-commit loading preventing PR self-disabling, `stdin=DEVNULL` + `HG-STOP-OK` receipt check, `100` max `$0` scorecard without OTLP, and offline fallback (`skip` vs `escalate`).
  2. `>= 20` real PRs/slices scored in `advisory` mode; System-1 vs System-2 agreement documented before enabling `blocking`.
