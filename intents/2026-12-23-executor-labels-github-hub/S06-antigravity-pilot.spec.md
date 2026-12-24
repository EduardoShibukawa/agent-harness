---
kind: spec
id: AH-I014-S06
intent: AH-I014
milestone: M1
title: "First Antigravity second opinion on a real PR"
state: draft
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
  verdict: adjust
  family: qwen
  model: qwen/qwen4-35b-a3b
  rubric: "RUBRIC v3 §C"
  spec_hash: 46bcde6aeb869dacd5c37effdefec70e76f1c65b30059c4d0f092a33c8a6be65
  at: 2026-12-24T12:15:46Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51581967014
owner_only: false
pr: null
updated: 2026-12-24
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
   `Second opinion (advisory)`, has one line `Reviewed SHA: <40 characters>`, names no other SHA, and
   lists findings with file and line. The reviewed SHA is the head of the PR when the comment is
   posted: if the head moved during the reading, Antigravity reads the new head before it comments.
2. **The record.** `docs/reports/2026-12-23-antigravity-second-opinion.md` holds a `Reviewed PR: #<n>`
   line, the same `Reviewed SHA:` line as the comment, one table row per finding, confirmed or rejected with the reason, and a
   `Missed by the rubric review:` line with the finding ids or `none`. `docs/INDEX.md` links it.
3. **The role.** A `## Second opinion` section in EXECUTOR.md: it says the opinion is advisory, has a
   `When:` line (when to ask) and a `Form:` line (the form of the comment), and states on one line
   that it is never a check, a status or a merge condition.

Out:

- Code written by Antigravity, unless the owner labels a SPEC for it.
- Antigravity in llm-homelab: its SPEC is written there after this pilot.
- Any change to the rubric or the merge rule.

## Done when

- [ ] **AC-1** The report names the reviewed PR and SHA, has at least one finding or states that there was none,
      every finding has a result and a reason, and it says which findings the rubric review missed.
- [ ] **AC-2** EXECUTOR.md has the section with the advisory statement, `When:`, `Form:` and the
      sentence that it is never a check, a status or a merge condition.
- [ ] **AC-3** `docs/INDEX.md` links the report.
- [ ] **BC-1** Boundary check: the real PR, with more than 300 changed lines, has one such comment, from
      an account other than the owner's. The only SHA it names is the reviewed one: it equals the
      report's, and it was the head of the PR when the comment was posted, by GitHub's push history;
      any other commit of the PR fails. It lists each finding's file and line (or `No findings.`).

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
# AC-1: finding rows are | F1 | file:line | finding | confirmed or rejected | reason |
r=docs/reports/2026-12-23-antigravity-second-opinion.md
grep -qE '^\| F[0-9]+ \|' "$r" || grep -qx 'No findings.' "$r" || exit 1
if grep -E '^\| F[0-9]+ \|' "$r" | grep -vqE '\| (confirmed|rejected) \| [^ |][^|]* \|$'; then exit 1; fi
grep -qE '^Missed by the rubric review: (none|F[0-9]+(, F[0-9]+)*)$' "$r" || exit 1
OPINION_PR=$(sed -n 's/^Reviewed PR: #\([0-9][0-9]*\)$/\1/p' "$r"); test -n "$OPINION_PR" || exit 1
sha=$(sed -n 's/^Reviewed SHA: \([0-9a-f]\{40\}\)$/\1/p' "$r"); [[ "$sha" =~ ^[0-9a-f]{40}$ ]] || exit 1
# AC-2
s=$(awk '/^## Second opinion/{f=1;next} /^## /{f=0} f' intents/EXECUTOR.md)
grep -qi 'advisory' <<<"$s" || exit 1
grep -q '^When: ' <<<"$s" || exit 1
grep -q '^Form: ' <<<"$s" || exit 1
grep -qF 'never a check, a status or a merge condition' <<<"$s" || exit 1
# AC-3
grep -qF '2026-12-23-antigravity-second-opinion.md' docs/INDEX.md || exit 1
# BC-1
repo=repos/EduardoShibukawa/agent-harness
test "$(gh api "$repo/pulls/$OPINION_PR" -q '.additions + .deletions')" -gt 300 || exit 1
id=$(gh api --paginate "$repo/issues/$OPINION_PR/comments" -q '.[] | select((.body|startswith("Second opinion (advisory)")) and .user.login!="EduardoShibukawa") | .id')
[[ "$id" =~ ^[0-9]+$ ]] || exit 1 # exactly one comment
c=$(gh api "$repo/issues/comments/$id" -q .body | tr -d '\r')
at=$(gh api "$repo/issues/comments/$id" -q .created_at)
# the comment names the report's SHA, once, and no other
test "$(grep -E '^Reviewed SHA: ' <<<"$c")" = "Reviewed SHA: $sha" || exit 1
test "$(grep -oE '\b[0-9a-f]{40}\b' <<<"$c" | sort -u)" = "$sha" || exit 1
# that SHA was the head of the PR when the comment was posted: the last push up to that time
ref=$(gh api "$repo/pulls/$OPINION_PR" -q .head.ref)
head=$(gh api --paginate "$repo/activity?ref=refs/heads/$ref&per_page=100" -q '.[] | [.timestamp, .after] | @tsv' | awk -v t="$at" '$1 <= t' | sort | tail -n 1 | cut -f 2)
test "$head" = "$sha" || exit 1
if grep -qx 'No findings.' "$r"; then grep -qF 'No findings.' <<<"$c" || exit 1; else
  while IFS='|' read -r _ _ loc _; do
    loc=$(tr -d ' `' <<<"$loc"); [[ "$loc" =~ :[0-9]+$ ]] || exit 1
    grep -qF "$loc" <<<"$c" || exit 1
  done < <(grep -E '^\| F[0-9]+ \|' "$r")
fi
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

`priority: 3` only orders this SPEC among AH-I014's SPECs (EXECUTOR takes the INTENT's priority
first, then the SPEC's). The INTENT's priority stays 1.

- **S05** proves the bot identity and the queue first.
- The reviewed PR is any open one that fits Scope 1 when this SPEC starts; its number goes in the
  report. The comment changes no file of that PR, so it collides with none.
- [AH-I007-S03](../2026-12-22-repo-process-automation/S03-review-round-actions.spec.md) and
  [AH-I007-S04](../2026-12-22-repo-process-automation/S04-executor-round-actions.spec.md) (on hold)
  also edit `intents/EXECUTOR.md`. No order is required: this SPEC adds its own section, and whichever
  lands later merges `main` first and keeps the other's text.
- [AH-I009-S04](../2026-12-22-org-migration-xbuka/S04-rounds-github-app.spec.md) changes the token of
  the Actions rounds only; this SPEC uses the bot credential of S05 and none of its files.

## Size and risk

- Risk class: **low**.
- 1 slice, the largest about 120 diff lines with tests.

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
| The opinion describes code that is no longer the head | the comment names one SHA, and BC-1 accepts it only if it was the head when posted |
| The opinion is read as an approval | the first line says advisory, and no check or status is created |
| Wrong findings cost time | the report records each rejection; the role stays only if the findings help |
| No open PR has more than 300 changed lines and a rubric review | the SPEC goes to `blocked` with that question; a smaller PR is not substituted |
| The bot credential or the Antigravity run fails on the Mac | one retry, then `blocked`; the owner's account is never used instead |

Rollback: revert the PR and delete the comment (the bot that wrote it, or the owner as repo admin,
can delete it); no gate depends on it.

## Questions for the owner

None open after the owner's decisions on this SPEC ([INTENT, Owner decisions](INTENT.md#owner-decisions)).
It also rests on answers 4 and 7 in the [INTENT](INTENT.md#open-questions): Scope 1, 3 and the steps the
owner does by hand.

| Date | Owner decision on S06 | Where it is in this SPEC |
|---|---|---|
| 2026-12-24 | After the judge's `adjust`, S06 is adjusted before anything else: "Ok, s06 ajuste s03 dr o judge de novo então" (chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8Bz2c7jesoRh95AHQVjjwu) | Scope 1 and 2, BC-1 (the reviewed head SHA) |
| 2026-12-24 | S03 and S06 may be approved, and if there are adjustments they are made first and approval follows: "Pode aprovar os dois, se tiver ajustes, peçam para ele fazer e depois já aprovar também." (relayed by the coordinating session, no message id) | the approval of this SPEC comes after these adjustments and a passing verdict on this text |

The second decision replaces the general one of 2026-12-23 for this SPEC. This text approves nothing:
only the `approval` block does.
