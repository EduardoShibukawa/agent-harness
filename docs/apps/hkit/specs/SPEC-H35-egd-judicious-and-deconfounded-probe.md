---
type: Spec
id: SPEC-H35
title: EGD-Judicious Lite, Passive RED Telemetry, and De-Confounded Probe
description: "Address Judge audit findings on egd_probe (keep 3/21 count exact, add test_after control, make property prompt domain-agnostic, test >=2 models at n>=10), pilot EGD-Judicious Lite in worker_brief.md (post-impl verify audit in verify/SKILL.md without MCP bleed), and collect passive RED/test-first telemetry from hook_events.jsonl + Bronze connectors."
rag_index: false
tags: [spec, e5, egd, probe, worker-brief, telemetry, pilot, a-b]
related:
  - docs/INDEX.md
  - docs/architecture/ARQ-H01-adaptive-harness-vision.md
  - docs/adr/ADR-H06-progressive-project-skills-mcp.md
  - docs/specs/SPEC-H36-project-skill-calibration-and-mcp.md
  - harness/egd_probe/README.md
  - harness/egd_probe/prompts.py
  - templates/worker_brief.md
  - skills/verify/SKILL.md
created: 2026-11-28T00:00:00Z
updated: 2026-11-28T00:00:00Z
horizon: E5
adrs: [ADR-H04, ADR-H06]
status: draft
delivery: partial
delivery_note: "AC-4 blocked on funded A/B runs (T04)"
acs:
  - AC-1
  - AC-2
  - AC-3
  - AC-4
---

# SPEC-H35 — EGD-Judicious Lite, Passive Telemetry & De-Confounded Probe

## 1. Context & Empirical Evidence

`harness/egd_probe/` measured (`cent-ai/hy4-flash-free`, `n=3`/arm):
- **`feature` (9 runs):** `egd_judicious` (`<= 60L` selective edge/negative tests + 1 bounded `random.Random(42)` fuzz check) reached `1.0` median (`2/3` perfect, `70.9k` tok) vs `baseline` `0.9973` (`1/3`, `53.1k` tok) and `property` `0.8995` (`1/3`).
- **`discovery` (18 runs):** `property` (`<= 80L` + `random.Random(42)`) hit `3/3` perfect (`1.0`, `59.6k` tok), `egd_judicious` hit `2/3` (`1.0`, `69.7k` tok), while `baseline`, `bdd`, `sbe`, and `egd` scored `1/3`.
- **Audit findings closed:** (a) `README.md:181-185` now reports `3/21` (`14.3%`) `red_green` across the 21 valid test-first runs, (b) `red_green` showed no causal correlation with quality (`0/3` on winning `discovery` `property` and `feature` `egd_judicious`), (c) `baseline` had `local_test_lines=0`, lacking a `test_after` control, and (d) `egd_judicious` (`prompts.py:187-189`) and `DOMAIN_CFG[*]["property"]` (`prompts.py:36-91`) leaked domain-shaped phrases/rule checklists. Because `hook.rs` (`749/750L`) and `hook_state.rs` (`739/750L`) are at cap and blocking `RedState` hooks break Rust stub compilation, inline `#[cfg(test)]`, and pure refactors, `RedState` enforcement is explicitly rejected.

## 2. Acceptance Criteria

- **AC-1 (De-Confounded `egd_probe` Controls):**
  - Add `"test_after"` to `APPROACHES` (`CONTROL = ("baseline", "test_after")` in `prompts.py` and `LEVELS` in `report.py`: implement first, then write `<= 60L` self-tests and run pytest) to separate *writing self-tests* from *EGD test-first*.
  - Remove implicit domain-shaped examples (`"unknown inputs, caps/floors, rounding ties, idempotent replays"`) from `egd_judicious`, and replace `DOMAIN_CFG[*]["property"]` itemized hidden-rule checklists with a **domain-agnostic** instruction (`"conservation, monotonicity, idempotency, and boundary invariants over the public API using bounded random.Random(42) sequences"`). Update `harness/tests/test_egd_probe.py` to enforce zero domain-rule leakage across all arms.
- **AC-2 (`egd_judicious` Lite in `worker_brief.md` & Post-Impl Audit in `verify/SKILL.md`):**
  - Add the 3-step `egd_judicious` Lite guide into `templates/worker_brief.md` (§4/§5, `<= 8` lines delta): (1) clarify open ambiguities via `orca orchestration ask` before coding, (2) write `<= 60L` selective boundary/negative tests + 1 bounded fuzz/property check, (3) verify every AC against executed receipts before `worker_done` (keep `hkit-mcp` references **out** of global templates/skills until Phase B `ADR-H06` graduation so the non-MCP control arm stays uncontaminated).
  - Update `skills/verify/SKILL.md` (`41/60L` -> stays `<= 60L` for `skills.rs:132`) strictly for **post-implementation verification** (audit each brief AC against executed test receipts and run diff-scoped `--tier3` when warranted).
- **AC-3 (Passive Process-Fidelity Telemetry Without `tool_spans`):**
  - Because `crates/hkit-cli/src/tool_spans.rs:206-229` omits `target_path`/`command`, extract passive `test_first` and `red_observed` telemetry in a dedicated `data-ml/src/hkit_data/` helper (`<= 750L`, avoiding overflow in `connectors.py` `697L` / `medallion.py` `675L`) by reading existing `.storage/harness/hook_events.jsonl` + Bronze session connectors (`opencode`/`claude`/`pi`) and writing a session projection that **preserves `pain_score == 0` sessions** (no survivorship bias from `medallion.py:583`).
- **AC-4 (Settlement A/B Pilot for `ADR-H06`):**
  - **Phase A (Probe):** `n >= 10` reps × `>= 2` models comparing `baseline`, `test_after`, `egd_judicious`, and `property` on `feature` + `discovery`.
  - **Phase B (Orca Worktrees):** `n >= 6` paired real slices (`Control` vs `egd_judicious` Lite vs `egd_judicious` Lite + `SPEC-H36` `hkit-mcp` via pilot host config), measuring `active_tokens`, `wall_sec`, `mutation.rs --tier3` kill rate, Gate 0/1/2 escapes, and passive `red_observed`. Promote `ADR-H06` only if defect escape drops `>= 5%` with `active_tokens <= +10%` and zero `thrash_count`/`HG-STOP-UNSATISFIED` regressions.

## 3. Non-Goals

- Zero blocking `RedState` machine in `crates/hkit-core/src/hooks.rs` or `crates/hkit-cli/src/end_gate.rs` (retain existing `contract.rs` `red_proof` for `tests_frozen` briefs only).
- Zero per-leaf-task adversarial `reviewer` subagent spawning (use `hkit verify --tier3` + PR-level Gate 0/1/2 `reviewer`).
- Zero edits to `crates/` Rust source files in this spec.

## 4. Verification (Fail-Closed)

`cargo test -q` (`skills.rs:132` `<= 60L` check), `uv run pytest harness/tests/ -q`, `cd data-ml && uv run pytest -q`, and `hkit verify --diff --repo .` PASS.

## 5. Log

- 2026-12-11: AC-1, AC-2 and AC-3 already had code and tests but no citations and no task
  coverage. Added `SPEC-H35:AC-1..AC-3` citations to `harness/tests/test_egd_probe.py`,
  `data-ml/tests/test_process_telemetry.py` and `crates/hkit-cli/src/skills.rs`, and recorded the
  shipped work as `docs/tasks/SPEC-H35/T01..T03`. Status stays `draft`: AC-4 is an A/B pilot with
  real runs, so it has no test to cite (`docs/tasks/SPEC-H35/T04.md`).
- 2026-12-21: AC-4 runner adapted to use Workshop built-in agent (Elixir) instead of opencode.
  Smoke test passed: baseline/simple quality=1.0, 16,625 tokens, 15s, 8 steps with
  `nvidia/nemotron-3.5-lightning-30b-a3b` via NVIDIA NIM. Runner: `harness/egd_probe/runner_elixir.py`.
  Mix task updated to accept `--base` and `--key` for custom API endpoints.
