---
kind: spec
id: AH-I013-S01
intent: AH-I013
milestone: G1
title: "Contract layer adopted into --layer all for docs/apps/*/tasks/"
state: approved
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: S01-contract-layer-in-all.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T14:57:58Z
  spec_hash: 1ae5965220826a379f52d7375778b3391030490b212936b23148caa67c028e4d
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEBbLtq6iEU1TigKafcNYhzf
  quote: "Pode aprovar os dois, se tiver ajustes, peçam para ele fazer e depois já aprovar também."
judge:
  verdict: ready_with_caveats
  family: openai-codex
  model: codex (local CLI, read-only, via Orca dispatch ctx_fafd1e8bd394)
  rubric: "RUBRIC v3 §9 Part C"
  spec_hash: 1ae5965220826a379f52d7375778b3391030490b212936b23148caa67c028e4d
  at: 2026-12-24T14:57:58Z
  findings: "SC1 = 1: BC-1 uses PLANTED and FIXED shell variables that the verifier does not define; all other criteria 2 (total 19/20)"

pr: null
owner_only: false
updated: 2026-12-24
---

# AH-I013-S01 — Contract layer adopted into `--layer all` for `docs/apps/*/tasks/`

> **Draft.** No open question: the three technical choices are recorded under "Decisions". Nothing
> here runs until the SPEC is approved by hash, after the pre-check and the judge.

## Why

Covers all three done criteria of [AH-I013](INTENT.md). The adoption rule at
`crates/hkit-cli/src/layers.rs:110-111` ("A repo adopts the contract layer into `all` by
carrying task briefs") still looks for `docs/tasks/`, which SPEC-H79 replaced with
`docs/apps/<app>/tasks/`. So this repo carries task briefs in five app folders and CI's
`Verify` check never runs the contract layer, `HG-DOC-LINK` included. Two specs have already
drifted out of the contract (`SPEC-H79`, `SPEC-H80`: no horizon).

## Scope

In:

1. **Adoption rule.** One helper in `crates/hkit-cli/src/layers.rs` decides whether a repo
   carries task briefs: `docs/tasks/` is a directory, or any `docs/apps/<app>/tasks/` is (the
   same places `task_texts_for` in `crates/hkit-cli/src/contract.rs` already reads). `--layer all`
   runs the contract layer when it returns true. A repo without task briefs keeps today's
   behaviour (decision D1).
2. **Tests** in `crates/hkit-cli/src/layers_tests.rs` (73 lines today, so `verify_tests.rs`,
   already over 750 lines, does not grow): a fixture repo with only
   `docs/apps/x/tasks/T01.md` and a dead relative link fails `--layer all` with `HG-DOC-LINK`;
   the same repo with the link fixed passes; a repo with no task briefs keeps today's
   behaviour (the existing `test_verify_all_adopts_contract_only_when_task_briefs_exist`, in
   `crates/hkit-cli/src/verify_tests.rs`, stays green unchanged).
3. **Tree clean-up so `main` stays green.** `hkit verify --layer contract` on `3922d94`
   reports `SPEC-H79` and `SPEC-H80` with no horizon; with `horizon:` added (checked locally),
   it then reports both with no `acs` or `atrs`, and neither spec has AC ids in its text. Each
   gets `horizon: V2` (decision D2) and an `acs:` block written from its own text, plus whatever
   the layer then asks (decision D3). Any other finding on the PR's base is fixed the same way.
4. **Docs:** the adoption line in `docs/apps/hkit/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md`
   (AC-1 wording) names both places.

Out: new contract rules; the `status:` front matter field (audit N2); the review records
(audit N6); branch protection.

## Done when

- [ ] **AC-1** A repo whose only task brief is under `docs/apps/<app>/tasks/` runs the contract
      layer under `--layer all`: a dead relative link fails with `HG-DOC-LINK`, and passes once
      fixed. Test `ah_i013_s01_ac_1_*` in `layers_tests.rs`.
- [ ] **AC-2** A repo with no task briefs keeps today's result under `--layer all` (decision D1);
      the existing adoption test `test_verify_all_adopts_contract_only_when_task_briefs_exist`
      (`crates/hkit-cli/src/verify_tests.rs`, already on `main`) still passes, and this SPEC's PR
      does not change that file. New test `ah_i013_s01_ac_2_*` in `layers_tests.rs`, written by
      DRAFT task 2.
- [ ] **AC-3** `hkit verify --layer contract` exits 0 on the PR head (no finding outside
      `contract.legacy`).
- [ ] **AC-4** `SPEC-H06` names both task-brief places in its adoption rule.
- [ ] **BC-1** Boundary check, real CI: on this SPEC's PR, a temporary commit that adds a dead
      relative link to a tracked `.md` makes the required `Verify` check fail with `HG-DOC-LINK`
      in its log; the next commit removes the link and `Verify` passes. Both run links go in the
      PR's `Verification` artifact; the temporary link never reaches `main`.

## Verifier

Run from the repo root in bash. Every command must exit 0; a skipped test or an AC without a
named test that ran is a failure.

```sh
d=$(mktemp -d)
# AC-1 AC-2: every named test passes (nextest exits non-zero if any fails), and each AC has
# a PASS line (nextest prints one for each test it ran); no pipe, so a failure is not masked
TMPDIR=$d cargo nextest run -p hkit-cli --no-tests=fail --no-fail-fast -E 'test(/ah_i013_s01_/)' \
  --status-level pass > "$d/n.log" 2>&1 || { cat "$d/n.log"; exit 1; }
grep -q 'PASS.*ah_i013_s01_ac_1_' "$d/n.log" || exit 1
grep -q 'PASS.*ah_i013_s01_ac_2_' "$d/n.log" || exit 1
# AC-2: the existing adoption test ran and passed (a missing, renamed or ignored test is zero
# tests run, which fails), and the PR leaves its file unchanged
git diff --exit-code origin/main...HEAD -- crates/hkit-cli/src/verify_tests.rs || exit 1
TMPDIR=$d cargo nextest run -p hkit-cli --no-tests=fail --status-level pass \
  -E 'test(=verify::tests::test_verify_all_adopts_contract_only_when_task_briefs_exist)' \
  > "$d/a.log" 2>&1 || { cat "$d/a.log"; exit 1; }
grep -q 'PASS.*test_verify_all_adopts_contract_only_when_task_briefs_exist' "$d/a.log" || exit 1
# AC-3
cargo build -q -p hkit-cli && ./target/debug/hkit verify --layer contract || exit 1
# AC-4: one line of SPEC-H06 (the adoption rule) names both places
grep -F 'docs/tasks/' docs/apps/hkit/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md \
  | grep -qF 'docs/apps/<app>/tasks/' || exit 1
# BC-1: PLANTED and FIXED are the two head SHAs recorded in the Verification artifact
for s in "$PLANTED failure" "$FIXED success"; do
  set -- $s
  gh api "repos/EduardoShibukawa/agent-harness/commits/$1/check-runs" \
    --jq '.check_runs[]|select(.name|startswith("Verify"))|.conclusion' | grep -qx "$2" || exit 1
done
job=$(gh api "repos/EduardoShibukawa/agent-harness/commits/$PLANTED/check-runs" \
  --jq '.check_runs[]|select(.name|startswith("Verify"))|.id')
gh api "repos/EduardoShibukawa/agent-harness/actions/jobs/$job/logs" | grep -q 'HG-DOC-LINK' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| Adoption tests | `cargo nextest run -p hkit-cli` | cloud (PR CI `Test`) | AC-1, AC-2 pass |
| Contract layer on the tree | `hkit verify --layer contract` | cloud | exit 0 |
| Live gate | required `Verify` check on this PR | cloud | BC-1 holds |

## Decision (A/B)

None: no measurement.

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

- No open PR touches `layers.rs` or `layers_tests.rs` (checked 2026-12-23: open PRs #76 and
  #103 are `intents/` only).
- Order: task 3 (tree clean-up) before task 1 lands, so turning the layer on never makes
  `main` red.

## Size and risk

- Risk class: **high (changes when a verify gate runs)**.
- 4 slices, the largest about 120 diff lines (limit 300, tests included).

Touch files:

- `crates/hkit-cli/src/layers.rs`
- `crates/hkit-cli/src/layers_tests.rs`
- `docs/apps/hkit/specs/SPEC-H79-docs-by-app-and-task-required.md`
- `docs/apps/hkit/specs/SPEC-H80-pr-intent-result-and-artifacts.md`
- `docs/apps/hkit/specs/SPEC-H06-sdlc-doc-chain-and-anti-slop-gates.md`

## Risks and rollback

| Risk | What limits it |
|---|---|
| Every PR's `Verify` now also runs the task-diff and RED-proof rules for briefs under `docs/apps/*/tasks/`, which a PR that edits a brief may trip | `hkit verify --layer contract` is clean on the base (AC-3); the SPEC PR's own `Verify` run shows the cost; the findings name the rule, so a failing PR knows what to fix |
| Other repos that use `hkit` and keep briefs under `docs/apps/*/tasks/` start running the layer | That is the documented opt-in ("carrying task briefs"); with decision D1 a repo with no briefs sees no change |
| A slower `Verify` | The link check reads tracked `.md` files only; the PR records the `Verify` duration before and after in `Verification` |

Rollback: revert the `layers.rs` commit; the horizons and the doc line can stay.

## Decisions

Technical choices, decided by the coordinator session on 2026-12-23 from the author's
recommendations; they are not owner answers.

| # | Choice | Options considered | Decision and why | Incorporated in |
|---|---|---|---|---|
| D1 | Which repos run the contract layer under `--layer all` | (a) repos with task briefs in `docs/tasks/` or `docs/apps/<app>/tasks/`; (b) (a) plus `HG-DOC-LINK` alone in every repo; (c) every repo runs the whole layer | (a): it restores the written rule ("carrying task briefs") with the SPEC-H79 path and changes nothing for repos without briefs; adding a gate to every repo that uses `hkit` is a separate decision about the floor | Scope 1, AC-2 |
| D2 | Horizon of SPEC-H79 and SPEC-H80 | V2; V1; another per spec | V2: both were written on 2026-12-22 for the INTENT-V2 work (docs by app, PR artifacts), and 57 of the 79 specs with a horizon are V2 | Scope 3 |
| D3 | How SPEC-H79 and SPEC-H80 meet the contract's AC rule | write an `acs:` block from each spec's text; list both in `contract.legacy` | Write the ACs: both are live specs (`delivery: partial`), and skipping them would hide the drift this SPEC exists to catch | Scope 3, AC-3 |

## Questions for the owner

None.
