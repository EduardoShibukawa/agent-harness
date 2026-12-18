# V1 plan review — 2026-12-18

Review of the V1 plan `v1-plan-opus55-retry/docs/reports/2026-12-17-v1-plan-worker-specs.md`.
Cross-checks: `VISION_AND_MVP.md` (V1 scope), `basslet/.storage/handoff/HANDOFF.md`,
`docs/reports/2026-12-18-v1-milestone-prep.md`, the earlier plan
`v1-plan-opus55-verify/docs/reports/2026-12-18-v1-plan.md`, specs SPEC-H59..H66
(all `status: draft`), `basslet/.storage/receipts/latest.json`,
`basslet/.storage/t11-v1-recheck.txt`, `basslet/.storage/t11-r6-real-denial.txt`.

Scope: docs only. No code, no merge, no push, no spec status flip.

## 1. Strengths

- Self-contained per-slice worker specs (`spec`, `acs`, `touch`, `tests_frozen`, `done_when`, `alvo`, `restrictions`) in the house format; the restrictions are enforceable (no `--no-verify`, no core edits, no spec flips, frozen test lists).
- Ordering rationale with dependency hints: S4 first (quick win; shrinks to a receipt task since T11 is done), S8 early (verifiability), S5 before S7/S1/S2, S2 last, S6 gated on E1.
- Evidence review table with sources and V1 implications; records the T11 conflict (HANDOFF §3 vs §7) and the CI soft-enforcement finding.
- All eight specs confirmed `status: draft`; flip policy explicit (slice merges + owner approval).

## 2. Gaps (factual corrections)

1. **T11 is not an open blocker.** The re-run at `1723ca6a` shows 9/9 with `branch=seatbelt`, EXIT=0
   (`basslet/.storage/t11-v1-recheck.txt`, `basslet/.storage/t11-r6-real-denial.txt`).
   The S4 alvo items (ERL_ROOT fix, boot-abort removal, positive control) are already done;
   the slice shrinks to a receipt task (H62-T15). The HANDOFF §3 vs §7 conflict is resolved in
   favor of "done" (see `v1-plan-opus55-verify/docs/reports/2026-12-18-v1-plan.md` §1).
2. **Receipt claim is stale.** The plan cites `blake3:708973ec4861`; the latest receipt is
   `blake3:ae46a1917aa1` (git_sha `1092f948`, 1310/1310 tests, PASS, layers=all, ratchet=PASS)
   (`basslet/.storage/receipts/latest.json`).
3. **Risk tiers are overstated.** Only the deterministic floor + advisory `hkit risk` exist in
   source; JEV R2 and the autonomy policy (L1–L4 mapping) are not built. S7 needs H65-T03
   (JEV raise-only), H61-T02 (autonomy policy), H65-T04/T05 (role cards, docs role).
   The installed `~/.local/bin/hkit` (2026-12-13) lacks `hkit risk`, so S7's black-box probes
   require the S0-T1 reinstall (D8).
4. **S5 touch list is wrong.** O2/O3/O4 spans/metrics live in the Elixir workshop
   (`projects/orchestrator/lib/workshop/trace`, `metrics`), not `adapters/opencode_plugin.ts` + `data-ml`.
   The eval kit exists (T14) but no eval JSONL exists yet (H62-T16).
5. **S8 "docs only" is wrong.** The A4 DoD gate is code (fail-closed gate) (H66-T03).
6. **S6 conflates two decisions.** Making checks required is a GitHub setting (owner, E1);
   the slice's worker work is C2 workshop-gate job (needs hkit risk + H66-T03 DoD gate),
   C3 post-merge, C4 setup apply; C5 auto-merge engine stays off.
7. **S1 is too big for the free-model budget.** Split into H59-T01..T05 (config schema;
   init plan/apply; discoverability; profile metrics + promotion; second-repo proof).
   Its done_when `cargo test -p hkit-cli setup` has no matching test target; H59-T01 must
   precede H59-T02/T04.
8. **S4 internal inconsistency.** `tests_frozen` freezes `denial_test.exs` while the alvo
   requires adding a positive control; moot if S4 shrinks to a receipt task.
9. **Missing S0 (MVP carry-over) and task-level slices** not covered by S1..S8: S0-T1
   (reinstall hkit), H62-T15 (sandbox receipt), H63-T03 (O2 spans), H62-T16 (eval baseline +
   code-mode keep/drop), S0-T5 (real dogfood run), H60-T04 (dream workshop role),
   H62-T17 (code-mode host outside shim), H62-T18 (capability API freeze),
   H62-T19 (real worker dispatch).

## 3. Risks

- Ordering: S6 gated on E1; S2 depends on S1/S5/S7 evidence; S1 promotion (AC-5) needs S5
  metrics; S7 needs hkit risk (D8) and S5 eval signal; H66-T03 (S8) must precede H64-T04 (S6 C2).
- Environment: real-branch proofs must run in an Orca terminal outside the shim (E2);
  without E2/E3 the sandbox and code-mode slices cannot run.
- Model: NVIDIA timeouts (E5) — default to the opencode free pool; split slices over ~70 LLM calls.
- Gate: the contract gate demands full AC coverage for non-draft specs; status flips are
  owner-gated (E6).

## 4. Missing dependencies

Owner decisions: E1, E2, E3, E5, E6 (E4 resolved, see §6). Prerequisites:
D8 (reinstall global `hkit`; current binary lacks `hkit risk`) before S7 and S6-C2;
S0 carry-over before S5 (H63-T03 O2 spans) and S7 (hkit risk); H66-T03 (S8) before
S6-C2; H59-T01 before H59-T02/T04; H60-T01 before H60-T02..T04.

## 5. Corrected slice order (S1..S8) with done_when

Validated order: **S4 → S8 → S5 → S7 → S3 → S1 → S6 → S2** (S6 gated on E1).

| # | Slice | Spec | Why here (validated position) | done_when (corrected) |
|---|---|---|---|---|
| 1 | S4 | SPEC-H62 | T11 already proven (9/9 `branch=seatbelt` at `1723ca6a`); slice shrinks to the sandbox receipt task | H62-T15: run the real-branch denial suite in an Orca terminal outside the shim; write `.storage/receipts/sandbox_real.json` `{git_sha, tree_hash, branch counts}`; fail if any test took the fail-closed branch; recorded output shows 9/9 `branch=seatbelt`, EXIT=0 |
| 2 | S8 | SPEC-H66 | makes every later slice verifiable; required before S6-C2 | fail-closed A4 DoD gate implemented as code (H66-T03) + `hkit verify --layer contract` PASS + `mise run test-all` PASS; all specs remain `draft` |
| 3 | S5 | SPEC-H63 | produces the metrics S1 promotion (AC-5) and S2 evidence consume; O2/O3/O4 live in the Elixir workshop | eval report JSON with measured `trace_coverage >= 95%` and `span_completeness = 100%` from real runs (not asserted) + `mise run eval-pipeline` and `mise run ci-gate` PASS + `hkit verify --diff --ratchet --layer all` PASS |
| 4 | S7 | SPEC-H65 | needs `hkit risk` (D8) and S5 eval signal; adds H65-T03 (JEV raise-only), H61-T02 (autonomy policy), H65-T04/T05 (role cards, docs role) | `mise run judge` PASS; black-box `hkit risk` probes against the real `~/.local/bin/hkit` showing the correct class per branch; `mise run test-all` PASS; critical/high stay L1 |
| 5 | S3 | SPEC-H61 / ADR-H07, ADR-H12 | parallel with S5/S7; docs-only | `hkit verify --layer contract` PASS + `docs/INDEX.md` row resolves; SPEC-H61 stays `draft` |
| 6 | S1 | SPEC-H59 | after S5 metrics for profile promotion decisions; split into H59-T01..T05 | H59-T01 config schema; H59-T02 init plan/apply atomic (no write before confirm); H59-T03 discoverability link from `AGENTS.md`; H59-T04 profile metrics + promotion report (`experimental` unless a measured comparison shows no success regression); H59-T05 second-repo proof; plus contract PASS and `mise run test-all` PASS |
| 7 | S6 | SPEC-H64 | blocked on E1; C2 needs hkit risk (D8) and H66-T03 (S8) | C2 workshop-gate job green on a real PR; C3 post-merge recording; C4 setup apply (least privilege, after D1); C5 auto-merge engine off; required-check enforcement owner-gated (E1) |
| 8 | S2 | SPEC-H60 | last: depends on S1/S5/S7 evidence | `cd data-ml && uv run pytest -q` PASS + `mise run test-all` PASS + `hkit verify --diff --ratchet --layer all` PASS; `--once` run receipt linking each proposal to its evidence; negative test: metric regression rejects the proposal |

Prerequisite slice (S0 carry-over) that precedes the order above: S0-T1
(reinstall hkit, D8), H62-T15 (sandbox receipt, S4), H63-T03 (O2 spans, feeds S5),
H62-T16 (eval baseline, feeds S5/S2), S0-T5 (real dogfood run).

## 6. Owner decisions (E1-E6)

| Decision | Status | Detail |
|---|---|---|
| E1 | open | GitHub Pro or public repo so `.github/workflows/ci.yml` can be made required (branch protection currently 403 on GitHub Free). Blocks S6 required-check enforcement. |
| E2 | open | Orca-terminal sandbox escape (§8 of handoff): accept, restrict with a shim/profile for Orca terminals, or limit to the verifier role. Blocks S4/H62-T15 real-branch runs and H62-T17. |
| E3 | open | Code mode outside the shim (Orca terminal / launchd). Needed for S4-related code mode, H62-T16/T17. |
| E4 | resolved | T11 reconciled: done, 9/9 `branch=seatbelt` re-run at `1723ca6a` (`basslet/.storage/t11-v1-recheck.txt`). |
| E5 | open | Confirm worker pool after the NVIDIA timeouts; confirm whether this slot or `basslet` is the integration branch. |
| E6 | open | Which slice, if any, may flip a spec from `draft` to `active` (only after the slice merges and the owner approves). |
