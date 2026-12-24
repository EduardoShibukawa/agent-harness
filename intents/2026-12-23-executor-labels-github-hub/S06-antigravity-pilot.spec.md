---
kind: spec
id: AH-I014-S06
intent: AH-I014
milestone: M1
title: "First Antigravity second opinion on a real PR"
state: approved
exec: antigravity
priority: 3
depends_on: [AH-I014-S05]
needs_mac: false
draft: S06-antigravity-pilot.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T17:59:43Z
  spec_hash: 63481bba1ac4ef7572bc1715aee0fafd9aef5e9d45a5f92dde6b92a4f35e5a5a
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEWFRMXGin7Gc9FihDK1Mmcp
  quote: "Aprovo a S06"
  rule: null
judge:
  verdict: ready_with_caveats
  family: openai-codex
  model: codex (local CLI, read-only, via Orca dispatch ctx_16921d770cd8)
  rubric: "RUBRIC v3 §9 Part C"
  spec_hash: 63481bba1ac4ef7572bc1715aee0fafd9aef5e9d45a5f92dde6b92a4f35e5a5a
  at: 2026-12-24T17:59:23Z
  findings: "SC9 = 1: the state and closing-commit touch is not required by any AC; all other criteria 2 (19/20). Earlier qwen round (adjust, 46bcde6a) is superseded."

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
   lists each finding on a line `- F<n> <file>:<line>: <text>`, or has the line `No findings.` The
   reviewed SHA is the head of the PR when the comment is
   posted: if the head moved during the reading, Antigravity reads the new head before it comments.
2. **The record.** `docs/reports/2026-12-23-antigravity-second-opinion.md` has one `Reviewed PR: #<n>`
   line and the comment's `Reviewed SHA:` line, each once; one table, with one row per finding of the
   comment: `| F<n> | <file>:<line> | <finding> | confirmed or rejected | <reason> |`, or the line
   `No findings.` and no table; and one `Missed by the rubric review:` line with finding ids or
   `none`. `docs/INDEX.md` links it.
3. **The role.** A `## Second opinion` section in EXECUTOR.md: it says the opinion is advisory, has a
   `When:` line (when to ask) and a `Form:` line (the form of the comment), and states on one line
   that it is never a check, a status or a merge condition.

Out:

- Code written by Antigravity, unless the owner labels a SPEC for it.
- Antigravity in llm-homelab: its SPEC is written there after this pilot.
- Any change to the rubric or the merge rule.

## Done when

- [ ] **AC-1** The report names the reviewed PR and the reviewed SHA exactly once each. It has at least
      one finding, or states that there was none. Every finding has its own id, a file and line, a
      result (confirmed or rejected) and a reason. One line says which of them the rubric review missed.
- [ ] **AC-2** EXECUTOR.md has one `## Second opinion` section with the word advisory, a `When:` line, a
      `Form:` line, and on one line that it is never a check, a status or a merge condition.
- [ ] **AC-3** `docs/INDEX.md` links the report.
- [ ] **BC-1** Boundary check, read from GitHub: the PR of the report has more than 300 changed lines,
      and was open with a rubric review when the comment was posted. It has exactly one such comment,
      from an account other than the owner's. The only SHA the comment names is the report's, and it was
      the head of the PR when the comment was posted, by GitHub's push history; any other commit of the
      PR fails. The comment lists the same findings as the report, each with its file and line, or
      `No findings.`

## Verifier

Run from the agent-harness root in bash. Every command must exit 0. This SPEC adds no code and no test
suite, so the block is the test: each check has a name, works in a private `TMPDIR`, and the last line
fails when a named check did not run.

```sh
T=$(mktemp -d) || exit 1; export TMPDIR=$T
ran() { echo "$1" >> "$T/ran"; }
r=docs/reports/2026-12-23-antigravity-second-opinion.md
test -s "$r" || exit 1

# AC-1 identity: one PR line and one SHA line, and neither value appears again
test "$(grep -c '^Reviewed PR:' "$r")" -eq 1 || exit 1
test "$(grep -c '^Reviewed SHA:' "$r")" -eq 1 || exit 1
pr=$(sed -n 's/^Reviewed PR: #\([0-9][0-9]*\)$/\1/p' "$r"); test -n "$pr" || exit 1
sha=$(sed -n 's/^Reviewed SHA: \([0-9a-f]\{40\}\)$/\1/p' "$r"); test -n "$sha" || exit 1
test "$(grep -oE '#[0-9]+' "$r" | grep -cx "#$pr")" -eq 1 || exit 1
test "$(grep -oE '[0-9a-f]{40}' "$r" | grep -cx "$sha")" -eq 1 || exit 1
ran AC-1:identity
# AC-1 findings: every table row after the header is a full finding, and ids do not repeat
grep '^|' "$r" | tail -n +3 > "$T/rows"
row='^\| F[0-9]+ \| [^ |]+:[0-9]+ \| [^ |][^|]* \| (confirmed|rejected) \| [^ |][^|]* \|$'
if grep -vqE "$row" "$T/rows"; then exit 1; fi
sed -E 's/^\| (F[0-9]+) \| ([^ |]+) \|.*/\1 \2/' "$T/rows" | sort > "$T/report"
test -z "$(cut -d ' ' -f 1 "$T/report" | uniq -d)" || exit 1
if test -s "$T/report"; then
  if grep -qx 'No findings.' "$r"; then exit 1; fi
else
  test "$(grep -cx 'No findings.' "$r")" -eq 1 || exit 1
  if grep -q '^|' "$r"; then exit 1; fi
fi
ran AC-1:findings
# AC-1 missed: one line, and every id on it is a finding of the table
test "$(grep -c '^Missed by the rubric review:' "$r")" -eq 1 || exit 1
m=$(sed -n 's/^Missed by the rubric review: //p' "$r")
if test "$m" != none; then
  grep -qxE 'F[0-9]+(, F[0-9]+)*' <<<"$m" || exit 1
  for f in ${m//,/}; do grep -q "^$f " "$T/report" || exit 1; done
fi
ran AC-1:missed

# AC-2
test "$(grep -c '^## Second opinion$' intents/EXECUTOR.md)" -eq 1 || exit 1
awk '/^## Second opinion$/{f=1;next} /^## /{f=0} f' intents/EXECUTOR.md > "$T/role"
grep -qi 'advisory' "$T/role" || exit 1
grep -qE '^When: .+' "$T/role" || exit 1
grep -qE '^Form: .+' "$T/role" || exit 1
grep -qF 'never a check, a status or a merge condition' "$T/role" || exit 1
ran AC-2
# AC-3
grep -qF '](reports/2026-12-23-antigravity-second-opinion.md)' docs/INDEX.md || exit 1
ran AC-3

# BC-1 comment: exactly one, from another account, on the PR the report names
repo=repos/EduardoShibukawa/agent-harness
gh api "$repo/pulls/$pr" > "$T/pr" || exit 1
gh api --paginate "$repo/issues/$pr/comments" -q '.[]' > "$T/comments" || exit 1
jq -s '[.[] | select((.body | startswith("Second opinion (advisory)")) and .user.login != "EduardoShibukawa")]' "$T/comments" > "$T/opinion" || exit 1
test "$(jq length "$T/opinion")" -eq 1 || exit 1
at=$(jq -r '.[0].created_at' "$T/opinion")
jq -r '.[0].body' "$T/opinion" | tr -d '\r' > "$T/body"
ran BC-1:comment
# BC-1 PR: large enough, open at that time, and already reviewed with the rubric
jq -e --arg at "$at" '.additions + .deletions > 300 and .created_at < $at and (.closed_at == null or .closed_at > $at)' "$T/pr" > /dev/null || exit 1
jq -es --arg at "$at" 'any(.[]; .created_at < $at and (.body | test("(^|\n)#{1,3} *Review: rubric v[0-9]")))' "$T/comments" > /dev/null || exit 1
ran BC-1:pr
# BC-1 SHA: the report's, no other, and the head after the last push up to that time
test "$(grep '^Reviewed SHA:' "$T/body")" = "Reviewed SHA: $sha" || exit 1
test "$(grep -oE '[0-9a-f]{40}' "$T/body" | sort -u)" = "$sha" || exit 1
ref=$(jq -r .head.ref "$T/pr")
gh api --paginate "$repo/activity?ref=refs/heads/$ref&per_page=100" -q '.[]' > "$T/pushes" || exit 1
test "$(jq -rs --arg at "$at" '[.[] | select(.timestamp <= $at)] | max_by(.timestamp).after' "$T/pushes")" = "$sha" || exit 1
ran BC-1:sha
# BC-1 findings: the same ids, files and lines as the report, in both directions
sed -nE 's/^- (F[0-9]+) ([^ ]+:[0-9]+): .+$/\1 \2/p' "$T/body" | sort > "$T/listed"
test "$(grep -cE '^- F[0-9]+' "$T/body")" -eq "$(grep -c '' "$T/listed")" || exit 1
cmp -s "$T/listed" "$T/report" || exit 1
if test ! -s "$T/report"; then grep -qx 'No findings.' "$T/body" || exit 1; fi
ran BC-1:findings

# Every named check ran, once and in order: a missing or skipped one fails here
want='AC-1:identity AC-1:findings AC-1:missed AC-2 AC-3 BC-1:comment BC-1:pr BC-1:sha BC-1:findings'
test "$(tr '\n' ' ' < "$T/ran")" = "$want " || exit 1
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
- 1 slice, about 90 diff lines: a report, a link and a section. It has no tests.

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
| 2026-12-24 | After the second judge round, both SPECs are corrected: "Manda corrigir as duas" (relayed by the coordinating session, no message id) | AC-1, BC-1 and the Verifier |
| 2026-12-24 | S03 and S06 may be approved, and if there are adjustments they are made first and approval follows: "Pode aprovar os dois, se tiver ajustes, peçam para ele fazer e depois já aprovar também." (relayed by the coordinating session, no message id) | the approval of this SPEC comes after these adjustments and a passing verdict on this text |

The last decision replaces the general one of 2026-12-23 for this SPEC. This text approves nothing:
only the `approval` block does.
