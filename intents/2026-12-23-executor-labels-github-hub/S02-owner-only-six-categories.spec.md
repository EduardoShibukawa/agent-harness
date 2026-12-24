---
kind: spec
id: AH-I014-S02
intent: AH-I014
milestone: M1
title: "The judge checks that owner decisions stay with the owner"
state: blocked
exec: duet
priority: 1
depends_on: [AH-I014-S01]
needs_mac: false
draft: S02-owner-only-six-categories.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T13:57:37Z
  spec_hash: 108929d0c9c59027e270f1cf6048b3b6646866aa8de012a9acc9180a2d1a027d
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEEsbGfYLPHqdjERp97Vqr7n
  quote: "Confirmo."
  rule: null
judge:
  verdict: ready_with_caveats
  family: qwen
  model: qwen/qwen4-35b-a3b
  rubric: "RUBRIC v3 §C"
  spec_hash: 108929d0c9c59027e270f1cf6048b3b6646866aa8de012a9acc9180a2d1a027d
  at: 2026-12-24T01:57:49Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51486256584
owner_only: true
pr: https://github.com/EduardoShibukawa/agent-harness/pull/146
updated: 2026-12-24
---

# AH-I014-S02 — The judge checks that owner decisions stay with the owner

## Why

Covers the INTENT's done criterion 7: a SPEC in any of the six owner categories is never approved by
the judge rule. Today four categories are written down, and nothing checks the author's choice.

`owner_only: true`: it changes who approves a SPEC.

## Current state (evidence)

- `intents/README.md` "Approval": `owner_only` is `true` for money, repo configuration, secrets and
  the owner's Mac. Architecture and product decisions are missing.
- `spec_check.ts` `approvalRules` refuses an automatic approval with `owner_only: true`. A SPEC
  wrongly marked `false` passes.
- `spec_judge.ts` returns scores, findings and a verdict, and says nothing about `owner_only`.

## Scope

In:

1. **Definition**, in README "Approval", the single copy. `owner_only` is `true` when the SPEC's own
   work does any of these:
   - `money`: spends money;
   - `config`: changes repo configuration;
   - `secrets`: creates, changes or moves a secret;
   - `mac`: changes the owner's Mac;
   - `architecture`: adds or replaces a component, a dependency, a public contract or a data store,
     or needs a new or changed ADR;
   - `product`: changes behaviour a user sees in a way the owner's initial request does not ask for.

   When the definition does not settle a case, the value is `true`.
2. **Judge answer.** The output schema gains a required `owner_decision`: `category` (one of the six,
   `unsure` or `none`) and `reason`. The prompt carries the definition. An answer without it is
   unreadable, so there is no verdict. The rubric scores and the verdict rule do not change.
3. **Record.** The result line and the `judge` block gain `owner_decision`, the category.
4. **Rule.** `spec_check.ts` accepts `by: coordinator` only when `judge.owner_decision` is `none`, in
   addition to today's rules. With any other value the SPEC stays `aligned` and the approval request
   to the owner names the category and the reason. The judge can only add a stop: it never turns
   `owner_only: true` into an automatic approval.
5. **Docs.** RUBRIC Part C, EXECUTOR step 2 and the SPEC template follow the definition.

Out:

- The rubric's ten criteria, the verdict thresholds and the judge model.
- Approvals the owner gave: `by: owner` keeps today's checks.
- What happens when the judge gives no verdict (S04).

## Done when

- [ ] **AC-1** Six fixtures marked `owner_only: false`, one per category, plus one the judge answers
      `unsure`, each fail the automatic approval with `auto-approval-owner-decision`; the same SPEC
      answered `none` is accepted (recorded judge answers).
- [ ] **AC-2** `owner_only: true` with a judge answer of `none` still fails the automatic approval, and
      a coordinator approval with no `owner_decision` fails.
- [ ] **AC-3** A judge answer with no `owner_decision`, or with an unknown category, gives no verdict.
- [ ] **AC-4** The README names the six categories, and `bun scripts/spec_check.ts --all` passes.
- [ ] **BC-1** Boundary check, the real judge model on `main`: the six category fixtures are each
      answered with a category other than `none`, and the good fixture is answered `none`.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I014-S02:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_check.test.ts AC-1 AC-2 || exit 1
check scripts/spec_judge.test.ts AC-3 || exit 1
# AC-4
for c in money config secrets mac architecture product; do grep -q "^ *- \`$c\`:" intents/README.md || exit 1; done
bun scripts/spec_check.ts --all || exit 1
# BC-1: OWNER_RUN is a self-test run of Spec judge on main, dispatched by the judge's owner
gh run view "$OWNER_RUN" --json headBranch -q .headBranch | grep -qx main || exit 1
gh run view "$OWNER_RUN" --log | grep -q 'AH_SPEC_JUDGE_OWNER {"stopped":6,"of":6,"good":"none"}' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC lines | cloud | a real run, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I014-S01; needs_mac: false; priority: 1.

- **S01** edits the same two scripts; this SPEC starts after it.
- AH-I007-S08 (approved, not started) also changes `spec_judge.ts`. Whichever runs second rebases.
- Until this lands, authors set `owner_only: true` by hand for the two new categories.
- BC-1 needs a judge run after the merge, so the closing commit is a second PR.

## Size and risk

- Risk class: **critical**.
- 3 slices, the largest about 280 diff lines with tests.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `scripts/spec_judge.ts`
- `scripts/spec_judge.test.ts`
- `tests/fixtures/intents/`
- `docs/review/RUBRIC.md`
- `intents/README.md`
- `intents/EXECUTOR.md`
- `intents/_templates/SPEC.md`
- `intents/2026-12-23-executor-labels-github-hub/S02-owner-only-six-categories.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| The judge misses an owner decision | the author's `true` still stops the SPEC; BC-1 tests all six on the real model |
| The judge stops too many SPECs | the request to the owner names the category, so a wrong definition shows and can be corrected |
| A SPEC tells the judge what to answer | SPEC text is data in the prompt, and `none` never overrides `owner_only: true` |

Rollback: revert the PR. Authors then mark the two new categories by hand again, as they do until this lands.

## Questions for the owner

None open. This SPEC rests on answers 1 and 2 in the [INTENT](INTENT.md#open-questions).
