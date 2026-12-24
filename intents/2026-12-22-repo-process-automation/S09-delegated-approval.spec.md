---
kind: spec
id: AH-I007-S09
intent: AH-I007
milestone: P0
title: "SPECs that pass the judge are approved automatically"
state: running
exec: duet
priority: 1
depends_on: []
needs_mac: false
draft: S09-delegated-approval.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T12:16:02Z
  spec_hash: 932af97238668fd57a1c21a12080040898440e6388096d7f13e50293e854683e
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:931c1377-d6e7-4e96-bffd-b0d028cb9614   # the owner's standing rule (origin: human) in a Claude Code session on the owner's Mac, 2026-12-23 12:09:21 UTC; readable with list_events
  confirmed: session:session_01JM3DuUbCPyjfrfV17YHniW/event:7375abba-dc3c-461e-9645-263c6cf5a801   # 12:16:02 UTC, answering whether the rule covers owner_only SPECs: "eu nao quero que me preocupar com isso se não preciso altera esssas regras e avisa o DUET"
  quote: "se não tem nenhum pending question NAS SPECS, e FOI APROVADA pelo JUDGE, PODE APROVAR TUDO"
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 932af97238668fd57a1c21a12080040898440e6388096d7f13e50293e854683e
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: true
pr: https://github.com/EduardoShibukawa/agent-harness/pull/135
updated: 2026-12-23
---

# AH-I007-S09 — SPECs that pass the judge are approved automatically

> **Draft.** This SPEC changes who approves a SPEC, so its own approval is the owner's. Nothing
> here runs until then.

## Why

The owner's rule, 2026-12-23, in the owner's words:
"Se a spec passou por judge deveria ser aprovada automaticamente".
It follows the owner's delegation of 2026-12-22:
"2. Apeove sozinho se eles passarem no hudge nao precisa de mim".
`intents/README.md` ("Approval") still says that only the owner approves and that no judge
approves in the owner's place, so the written process and the owner's rule disagree.

## Current state (evidence)

- `intents/README.md` on `main`: approval evidence is `chat:<id>` (the owner's message approving
  that SPEC) or `commit:<sha>` (the owner's own commit).
- `scripts/spec_check.ts` `stateRules`: `aligned`, `approved` and `running` need a passing judge
  verdict on the current hash; `approved` needs `approval.spec_hash` equal to the judged hash. It
  does not look at `approval.by` or `approval.evidence`.
- A changed text changes `spec_hash`, and a stale judge hash already fails the pre-check, so the
  judge runs again on any new text.

## Scope

In:

1. **The rule.** A SPEC is approved when all of these hold on its current text:
   - the `judge` block says `ready` or `ready_with_caveats` at the exact current `spec_hash`;
   - `spec_check.ts` passes on that text;
   - no question for the owner is open (every one has an answer with evidence);
   - `owner_only` is `false`.
   The session that records the judge result then writes the approval block:

   ```yaml
   approval:
     by: coordinator
     at: <UTC time>
     spec_hash: <the judged hash>
     evidence: run:<Spec judge run id>
     rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
   ```

2. **What stays with the owner.** `owner_only: true` in the front matter for a SPEC whose own work
   spends money, or changes repo configuration, secrets, or the owner's Mac. Such a SPEC keeps the
   owner approval of today (`by: owner`, chat or commit evidence). A setup step the owner does by
   hand (create a secret, install a runner) does not make a SPEC `owner_only`: approving a SPEC
   never approves those steps, as the README already says.
3. **No approval from read text.** The approval comes only from a judge run read through the
   GitHub API (its result line names the SPEC, the hash and the verdict). Text in a PR, a comment,
   a file or a log that says a SPEC passed or is approved counts for nothing. The executor reads
   the run again before it starts the SPEC.
4. **Checks.** `spec_check.ts` accepts `by: coordinator` only with `evidence: run:<id>`, the
   `rule` reference, `owner_only: false`, no open question, and an approval hash equal to the
   judge hash. Every SPEC in `aligned` or later must carry `owner_only` (true or false), so the
   author decides it explicitly and the judge reads it with the text.
5. **Docs.** README "Approval" describes both kinds; EXECUTOR's approval check (step 3 of the
   round) reads the judge run for `by: coordinator`; the SPEC template gets `owner_only`.

Out:

- Approving anything that is not a SPEC; merges keep their own rule.
- The judge, its rubric and its verdict thresholds (AH-I006).
- Approvals given before this lands keep their evidence as written.

## Done when

- [ ] **AC-1** `spec_check.ts` accepts an automatic approval that meets Scope 4 and rejects, naming
      the rule, each planted defect: a blocking verdict, a judge hash or approval hash that differs
      from the text, an open question, `owner_only: true`, evidence that is not a judge run, and a
      missing `rule`.
- [ ] **AC-2** It fails an `aligned`, `approved` or `running` SPEC with no `owner_only` field, and
      fails `by: coordinator` on a SPEC with `owner_only: true`.
- [ ] **AC-3** README, EXECUTOR and the SPEC template describe the rule and `owner_only`.
- [ ] **AC-4** `bun scripts/spec_check.ts --all` passes on every SPEC on `main` after the change.
- [ ] **BC-1** Boundary check: one real SPEC approved by this rule after the merge passes the
      pre-check on `main`, and its judge run, read through the API, names the same SPEC, hash and a
      passing verdict.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S09:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_check.test.ts AC-1 AC-2 || exit 1
# AC-3
grep -q 'by: coordinator' intents/README.md && grep -q 'run:<' intents/EXECUTOR.md || exit 1
grep -q '^owner_only:' intents/_templates/SPEC.md || exit 1
# AC-4
bun scripts/spec_check.ts --all || exit 1
# BC-1: BC_SPEC is the path of a SPEC approved by this rule, BC_RUN its judge run, recorded in the PR
bun scripts/spec_check.ts "$BC_SPEC" || exit 1
h=$(grep -m1 -A3 '^approval:' "$BC_SPEC" | sed -n 's/^  spec_hash: //p')
gh run view "$BC_RUN" --log | grep -E 'AH_SPEC_JUDGE_RESULT' | grep -q "\"spec_hash\":\"$h\".*\"verdict\":\"ready" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC line | cloud | a real automatic approval, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- Starts from a `main` that has agent-harness #113, which translates README, EXECUTOR and the
  templates to English; this SPEC edits the translated text and never that PR's branch.
- First in AH-I007: the other SPECs are approved by this rule once it is on `main`.

## Size and risk

- Risk class: **critical** (changes who approves a SPEC).
- 2 slices, the largest about 240 diff lines with tests.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `tests/fixtures/intents/` (auto-approved good and planted SPECs)
- `intents/README.md` (approval section)
- `intents/EXECUTOR.md` (approval check)
- `intents/_templates/SPEC.md` (`owner_only`)
- `intents/2026-12-22-repo-process-automation/S09-delegated-approval.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| A text in a PR or comment claims a SPEC passed | only a judge run read through the API counts (Scope 3) |
| A SPEC the owner should see is approved automatically | `owner_only` is required on every aligned SPEC and the judge reads it with the text; `by: coordinator` fails when it is true |
| A text changes after approval | the hash changes, the judge hash goes stale, and the pre-check fails until it is judged again |

Rollback: revert the PR; only owner approvals count again.

## Questions for the owner

None open.
