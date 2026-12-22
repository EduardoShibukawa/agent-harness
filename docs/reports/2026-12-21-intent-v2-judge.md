# INTENT-V2 planning set — independent judge review

Date: 2026-12-21. Reviewer: Antigravity worker (Orca dispatch `ctx_6439f8e4c780`,
task `task_7b1ba06074e7`), read-only. Prompt:
`.storage/orchestrator/intent-v2-judge-spec.md`. Scope: INTENT-V2 + vision docs +
flow audit + INDEX + invariants and repo reality.

## Round 1 — VERDICT: BLOCK

4 blocking issues found:

1. `docs/vision/open-items.md` item 6 body was corrupted (Web UI options copy-pasted
   under Evals) and its status contradicted INTENT §2.1 / §8.1.
2. Web UI stack contradicted: `docs/INTENT-V2.md` and
   `docs/vision/agent-feature-matrix.md` said "decided in SPEC" while the rest said
   separate open INTENT (Elixir and Rust candidates).
3. Wrong static test counts in `docs/reports/2026-12-21-flow-audit.md`: data-ml 837
   (actual 343) and harness 269 (actual 293; 201 in `harness/tests`).
4. Stale claim that `:tools`/`:tool_execute` were missing: `agent/tools.ex` already
   calls `:tool_defs`; only `:tool_execute` and extension loading are missing.

Non-blocking cleanups also listed: "Workspace owns" typo, cross-link ADR-H10/SPEC-H63,
channel host note, capability tier vs profile wording, pipeline stage count label,
local qwen vs qwen4, stale "Owner decides" prompts, and SPEC handoff notes
(`Code.eval_file/1` in extensions, Rustler crate vs 2-crate invariant,
`.harness/projects/agent/config.yaml` + mise task).

## Fixes applied in the working tree

- Rewrote `docs/vision/open-items.md` cleanly: items 1–4 and 6 decided, item 5 Web UI
  is the separate open INTENT with its own options; no duplicated body.
- Web UI wording aligned everywhere to "separate open INTENT; research first; Elixir
  and Rust candidates".
- Flow audit counts fixed and extension claims reconciled with `:tool_defs` today,
  `:tool_execute` planned, 8 built-in tool names.
- Added INTENT §4.3 "How hkit, Agent and Workshop work together" (responsibilities,
  one-way dependencies, end-to-end flow, degradation, shared data contracts).
- Observability section now cross-links ADR-H10 / SPEC-H63; hkit observability and
  shared contract added to the hkit vision.
- Non-blocking items applied (typo, labels, qwen4, SPEC handoff notes in INTENT §9).

## Round 2 — VERDICT: PASS

Re-judge by the same worker (dispatch `ctx_dbb03b79f764`, task `task_a532d7c58fc5`),
read-only. All 4 Round 1 blockers and the non-blocking cleanups were confirmed
resolved. §4.3 was confirmed to define one-way dependencies and data-only
observability contracts across hkit, Agent and Workshop; claims match repo reality and
invariants. One tiny non-blocking typo remained (duplicated `:agent_prompt`,
`:agent_result` in `workshop-revamp.md`); fixed after the verdict. The planning set is
ready to freeze as the INTENT baseline for the refactor plan and SPEC.
