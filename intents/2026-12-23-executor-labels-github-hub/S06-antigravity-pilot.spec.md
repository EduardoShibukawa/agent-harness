---
kind: spec
id: AH-I014-S06
intent: AH-I014
milestone: M1
title: "First Antigravity second opinion on a real PR"
state: judging
exec: antigravity
priority: 3
depends_on: [AH-I014-S05]
needs_mac: false
draft: S06-antigravity-pilot.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
  rule: null
judge:
  verdict: null
  family: null
  model: null
  rubric: null
  spec_hash: null
  at: null
  findings: null
owner_only: false
pr: null
updated: 2026-12-23
---

# AH-I014-S06 — First Antigravity second opinion on a real PR

## Why

Covers the Antigravity half of the INTENT's done criterion 5: one real task in its agreed role, a
second opinion that informs and never gates.

`owner_only: false`: it writes a report and a role description; the bot identity is a step the owner does by hand.

## Current state (evidence)

- No document gives Antigravity a role. The merge rule reads the rubric review and the checks.
- The owner's answer 4: Antigravity is the second opinion, starting in agent-harness.

## Scope

In:

1. **The task.** Antigravity reads one open agent-harness PR with more than 300 changed lines that
   already has a rubric review, and comments on it once, as the bot identity. The comment starts
   `Second opinion (advisory)`, names the full reviewed SHA, and lists findings with file and line.
2. **The record.** `docs/reports/2026-12-23-antigravity-second-opinion.md` lists each finding as
   confirmed or rejected with the reason, and says which ones the rubric review had missed.
3. **The role.** One paragraph in EXECUTOR.md: when to ask for a second opinion, the form of the
   comment, and that it is never a check, a status or a merge condition.

Out:

- Code written by Antigravity, unless the owner labels a SPEC for it.
- Antigravity in llm-homelab: its SPEC is written there after this pilot.
- Any change to the rubric or the merge rule.

## Done when

- [ ] **AC-1** The report has at least one finding or states that there was none, and every finding has
      a result and a reason.
- [ ] **AC-2** EXECUTOR.md describes the role and says it is advisory.
- [ ] **BC-1** Boundary check: the real PR has one such comment, from an account other than the owner's,
      naming a SHA of that PR.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
# AC-1: finding rows are | F1 | file:line | finding | confirmed or rejected | reason |
r=docs/reports/2026-12-23-antigravity-second-opinion.md
grep -qE '^\| F[0-9]+ \|' "$r" || grep -qx 'No findings.' "$r" || exit 1
if grep -E '^\| F[0-9]+ \|' "$r" | grep -vqE '\| (confirmed|rejected) \| [^ |][^|]* \|$'; then exit 1; fi
# AC-2
grep -qi 'second opinion.*advisory' intents/EXECUTOR.md || exit 1
# BC-1: OPINION_PR is the reviewed PR
c=$(gh api --paginate "repos/EduardoShibukawa/agent-harness/issues/$OPINION_PR/comments" -q '.[] | select((.body|startswith("Second opinion (advisory)")) and .user.login!="EduardoShibukawa") | .body')
test "$(grep -c '^Second opinion (advisory)' <<<"$c")" -eq 1 || exit 1
sha=$(grep -oE '\b[0-9a-f]{40}\b' <<<"$c" | head -n 1); test -n "$sha" || exit 1
gh api --paginate "repos/EduardoShibukawa/agent-harness/pulls/$OPINION_PR/commits" -q '.[].sha' | grep -qx "$sha" || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC lines | cloud | a real run, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I014-S05; needs_mac: false; priority: 3.

- **S05** proves the bot identity and the queue first.
- The reviewed PR is any open one that fits Scope 1 when this SPEC starts; its number goes in the PR.

## Size and risk

- Risk class: **low**.
- 1 slice, the largest about 90 diff lines with tests.

Touch files:

- `docs/reports/2026-12-23-antigravity-second-opinion.md`
- `docs/INDEX.md` (link to the report)
- `intents/EXECUTOR.md`
- `intents/2026-12-23-executor-labels-github-hub/S06-antigravity-pilot.spec.md` (state and closing commit)

## Steps the owner does by hand

1. Give Antigravity's session the bot credential created for S05.
2. Start Antigravity on the Mac.

## Risks and rollback

| Risk | What limits it |
|---|---|
| The opinion is read as an approval | the first line says advisory, and no check or status is created |
| Wrong findings cost time | the report records each rejection; the role stays only if the findings help |

Rollback: revert the PR and delete the comment; no gate depends on it.

## Questions for the owner

None open. This SPEC rests on answers 4 and 7 in the [INTENT](INTENT.md#open-questions).

Owner decision, 2026-12-23: this SPEC may be approved automatically when the judge passes it with no
open question in its text ([INTENT, Owner decisions](INTENT.md#owner-decisions)).
