---
kind: spec
id: AH-I007-S09
intent: AH-I007
milestone: P0
title: "Delegated approval of SPECs that pass the judge"
state: draft
priority: 1
depends_on: []
needs_mac: false
draft: S09-delegated-approval.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
judge:
  verdict: null
  family: null
  model: null
  rubric: null
  spec_hash: null
  at: null
  findings: null
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I007-S09 — Delegated approval of SPECs that pass the judge

> **Draft.** This SPEC changes who may approve a SPEC, so it is never approved by delegation:
> only the owner approves it, after the judge. Nothing here runs until then.

## Why

On 2026-12-22 the owner delegated approval, answering item 2 of the pending list:
"Aprovar por hash as SPECs que passarem no judge". In the owner's words:
"2. Apeove sozinho se eles passarem no hudge nao precisa de mim".
`intents/README.md` ("Aprovação (sempre humana)") still says that only the owner approves and
that no session, routine, review or judge approves in the owner's place, so the written process
and the owner's decision disagree. This SPEC writes the delegation into the process, with its
evidence and its limits, so the executor can check a delegated approval as strictly as an owner
one.

## Current state (evidence)

- `intents/README.md` on `main`: approval evidence is `chat:<id>` (the owner's message approving
  that SPEC) or `commit:<sha>` (the owner's own commit). Nothing else counts.
- `scripts/spec_check.ts` `stateRules`: `aligned`, `approved` and `running` need a passing judge
  verdict on the current hash, and `approved` needs `approval.spec_hash` equal to the judged hash.
  It does not look at `approval.by` or `approval.evidence`.
- On 2026-12-22 the executor round approved AH-I006-S01 at its judged hash under this delegation,
  with no rule in the repo describing it.

## Scope

In:

1. **The switch lives in the owner's file.** `docs/intent.md` (and llm-homelab `docs/INTENT.md`)
   gets a "Delegated approval" line: on or off, the date, and the owner's message id and words.
   Sessions read the switch there instead of searching the chat. The owner turns it off by editing
   that line or by saying so in the chat; a chat message that turns it off wins until the line is
   updated.
2. **Who and when.** With the switch on, the coordinator session, or a session it names in its
   brief, may approve a SPEC when every one of these holds:
   - the `judge` block has `ready` or `ready_with_caveats` at the current `spec_hash`;
   - every question in the SPEC has an owner answer with evidence (no open owner question);
   - the SPEC's front matter has `owner_only: false`.
3. **What stays the owner's (`owner_only: true`).** The author sets it, and the pre-check enforces
   it from the touch files and the text, for a SPEC that: spends money or raises a spending limit;
   changes who approves, the merge rule, `pause`, or the judge's verdict rules; changes secrets,
   repo settings, environments, branch protection or the Mac setup; or whose text the owner asked
   to see before approval. This SPEC is `owner_only: true`.
4. **Evidence.** A delegated approval block:

   ```yaml
   approval:
     by: coordinator            # owner | coordinator
     at: <UTC time>
     spec_hash: <the judged hash>
     evidence: run:<Spec judge run id>
     delegation: chat:<owner's delegation message id>
     quote: "<the owner's delegation words, verbatim>"
   ```

5. **Checks.** `spec_check.ts` adds a rule for `by: coordinator`: the switch in the intent file is
   on, `owner_only` is false, `delegation` is a chat id, `evidence` is a judge run, no question is
   open, and the approval hash equals the judge hash. The executor, before starting the SPEC, reads
   the run again and confirms its result line names this SPEC, this hash and a passing verdict,
   and reads the delegation message again by id (author is the owner).
6. **Docs.** README "Approval" becomes "Approval (owner, or delegated by the owner)" with the
   rules above; EXECUTOR's approval check names both kinds; the SPEC template gets `owner_only`
   and `delegation`.
7. **Records.** Every delegated approval is listed in the PR that carries it, with the judge run,
   so the owner can see each one without opening the SPEC.

Out:

- Approving anything that is not a SPEC (merges keep their own rule).
- Changing the judge, its rubric or its verdict thresholds (AH-I006).
- Approvals already given before this SPEC lands keep their evidence as written.

## Done when

- [ ] **AC-1** `spec_check.ts` accepts a delegated approval that meets every condition of Scope 5
      and rejects, naming the rule, each planted defect: switch off, `owner_only: true`, an open
      question, `evidence` that is not a judge run, `delegation` that is not a chat id, and an
      approval hash that differs from the judge hash.
- [ ] **AC-2** The pre-check fails a SPEC that touches `docs/intent.md`, `intents/README.md`, a
      workflow's `permissions` or `environment`, or names a spending limit, when it is marked
      `owner_only: false`.
- [ ] **AC-3** README, EXECUTOR and the SPEC template describe the delegated approval, and
      `docs/intent.md` has the "Delegated approval" line.
- [ ] **AC-4** `bun scripts/spec_check.ts --all` passes on every SPEC on `main` after the change.
- [ ] **BC-1** Boundary check: one real SPEC approved by delegation after this lands passes the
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
grep -q 'delegation:' intents/README.md && grep -q 'delegation' intents/EXECUTOR.md || exit 1
grep -q '^owner_only:' intents/_templates/SPEC.md || exit 1
grep -q 'Delegated approval' docs/intent.md || exit 1
# AC-4
bun scripts/spec_check.ts --all || exit 1
# BC-1: BC_SPEC is the path of a SPEC approved by delegation, BC_RUN its judge run, recorded in the PR
bun scripts/spec_check.ts "$BC_SPEC" || exit 1
h=$(grep -m1 -A3 '^approval:' "$BC_SPEC" | sed -n 's/^  spec_hash: //p')
gh run view "$BC_RUN" --log | grep -E 'AH_SPEC_JUDGE_RESULT' | grep -q "\"spec_hash\":\"$h\".*\"verdict\":\"ready" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC line | cloud | a real delegated approval, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 1.

- AH-I006-S01 delivery 2 (#111) is on `main`: README, EXECUTOR and templates already describe the
  judge step this SPEC builds on.
- This SPEC is `owner_only: true`: the owner approves it after the judge, never by delegation.
- Until it lands, approvals by delegation follow the owner's message of 2026-12-22 and are listed
  in their PR as Scope 7 says.

## Size and risk

- Risk class: **critical** (changes who may approve a SPEC).
- 3 slices, the largest about 240 diff lines with tests.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `tests/fixtures/intents/` (delegated good and planted SPECs)
- `intents/README.md` (approval section)
- `intents/EXECUTOR.md` (approval check)
- `intents/_templates/SPEC.md` (`owner_only`, `delegation`)
- `docs/intent.md` ("Delegated approval" line, the owner's words)
- llm-homelab `docs/INTENT.md` (the same line)
- `intents/2026-12-22-repo-process-automation/S09-delegated-approval.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| A session approves something the owner wanted to see | `owner_only` classes, enforced by the pre-check from touch files and text, and the owner's switch |
| A forged delegation | the switch lives in the owner's file; the executor reads the delegation message again by id and checks its author |
| A judge run is invented | the executor reads the run through the API and compares SPEC, hash and verdict |
| The owner wants to stop delegating | one line in `docs/intent.md`, or a chat message that wins until the line changes |

Rollback: revert the PR; only owner approvals count again.

## Questions for the owner

None open.

## Decisions taken by default

Non-blocking, taken as recommended unless the owner says otherwise before approving; a change
edits the text and the hash.

| # | Topic | Decision |
|---|---|---|
| Q25 | Where the delegation switch lives | a line in `docs/intent.md` with the owner's words, so sessions read it instead of searching the chat |
| Q26 | Which verdicts count | `ready` and `ready_with_caveats`, the two that move a SPEC to `aligned` today |
