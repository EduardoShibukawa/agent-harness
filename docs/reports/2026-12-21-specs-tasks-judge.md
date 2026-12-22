# Specs/tasks JUDGE — SPEC-H73, SPEC-H74, SPEC-H75 and 21 task files

Date: 2026-12-21. Judge: Antigravity worker (dispatch `ctx_1232d620fabd`, task
`task_4fef038003fd`, run `run_eab716533433`). Mode: read-only validation.

## Round 1 — BLOCK (4 blockers)

Validated SPECs, 21 tasks, updated INTENT-V2, open-items item 7 and INDEX. Two-way AC
coverage 100%, DAGs acyclic, autoresearch and Agent-language notes coherent. Blockers:

1. Task frontmatter keys `slice`, `risk`, `depends` are rejected by
   `schemas/spec_contract.schema.json` (`$defs.task`, `additionalProperties: false`).
2. SPEC-H73/T04 uses `Agent.Trust` from T02 but did not list T02.
3. SPEC-H73/T03 called `Agent.Observability.emit/2` from T08 without owning the module.
4. SPEC-H74/T01 and T03 omitted dependencies on SPEC-H73/T06 and T07.

Also noted: `hkit verify --layer contract` remained unverified (timed out at 90s).

## Fixes applied

1. Removed `slice`, `risk`, `depends` from all 21 task frontmatters; all specs and
   tasks now validate against `$defs.spec` / `$defs.task` (validated with the same
   jsonschema Draft 2020-12 check as `data-ml/tests/test_contracts.py`).
2. Dependencies now live in the spec task table and in a `Depends:` line in each task
   body. Updated: H73/T04 adds T02; H74/T01 adds H73/T06; H74/T03 adds H73/T06 and
   H73/T07.
3. H73/T03 emits structured event maps through an injected `:observe` callback
   (default no-op); T08 owns `Agent.Observability` and attaches its sink. No cycle.
4. Spec tables updated to match: SPEC-H73 T03/T04 rows, SPEC-H74 T01/T03 rows.

Open item: `hkit verify --layer contract --repo .` still times out at 90s; keep it
unverified until run with a longer timeout or fixed.

## Round 2 — PASS

Re-judged by the same worker (dispatch `ctx_10caf8ad1682`, task `task_cad1de158451`,
run `run_eab716533433`). VERDICT: PASS. All 4 blockers resolved: task frontmatters
clean, H73/T04 depends on T02, H73/T03 uses injected `:observe` callback, H74/T01+T03
include H73/T06 and T07; DAGs acyclic; AC coverage 100%; new planning notes coherent.
Non-blocking notes: open-items intro mentions items 7–9 (done); serialize SPEC-H75 T02
with T03 (shared `verify_span.rs`) and T02 with T04 (shared `main.rs`) when dispatching;
keep `hkit verify --layer contract` marked unverified (timed out at 90s).

## Round 3 — vision, milestones and SPEC-H76/H77 alignment

Dispatch `ctx_c65b43f238fb` (task `task_c3640506990d`, terminal
`term_667bd9e4a59570cca1b09422f9c38e4c`) returned **VERDICT: PASS** — V2 vision,
milestones and H73..H77 aligned. Validated VISION_AND_MVP, INTENT-V2 §2.2–2.3/§7,
open-items item 10, INDEX, SPEC-H74 non-goals, SPEC-H76, SPEC-H77 and all 31 task
files: schema keys clean, DAGs acyclic with matching Depends lines, 100% two-way AC
coverage, autonomy/decision-ladder models consistent, S0–S6 order matches the
dependency graph.

Non-blocking fixes applied: fixed the `open-items` links in SPEC-H76 and SPEC-H77 to
`../vision/open-items.md`; cited SPEC-H76/H77 in the VISION_AND_MVP V2 row; recorded
the dedup rule in SPEC-H77 T03 (reuse the SPEC-H74 T04 JEV cascade public API instead
of duplicating logic). `hkit verify --layer contract` remains unverified (timed out at
90s). No implementation started.
