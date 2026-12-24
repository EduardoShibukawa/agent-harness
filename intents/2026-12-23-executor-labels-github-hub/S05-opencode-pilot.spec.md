---
kind: spec
id: AH-I014-S05
intent: AH-I014
milestone: M1
title: "First opencode delivery: INTENT tables show the real SPEC states"
state: approved
exec: opencode
priority: 2
depends_on: [AH-I014-S01, AH-I014-S02, AH-I014-S03]
needs_mac: false
draft: S05-opencode-pilot.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T22:36:26Z
  spec_hash: e31314915a69b98462179fa05b5bce6425d7c18015ef61c395d3c485f0037116
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQq1YAc8X5WjBQQsiodQyWb
  quote: "Aprove"   # reply to "Aprova a S04 e a S05 assim mesmo?" (cmsg_01UxSukBWj4nVfUtqr2oC2zER51ho8hh82m8vF2Airfocv)
judge:
  verdict: ready_with_caveats
  family: qwen
  model: qwen/qwen4-35b-a3b
  rubric: "RUBRIC v3 §C"
  spec_hash: e31314915a69b98462179fa05b5bce6425d7c18015ef61c395d3c485f0037116
  at: 2026-12-24T02:19:35Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51490024846
owner_only: false
pr: null
updated: 2026-12-24
---

# AH-I014-S05 — First opencode delivery: INTENT tables show the real SPEC states

## Why

Covers the opencode half of the INTENT's done criterion 5 (one real task in its role) and the
agent-harness half of criterion 1 (one piece of work followed issue → SPEC → PR by links).

`owner_only: false`: it changes one check and documents; the bot identity is a step the owner does by hand.

## Current state (evidence)

- Each `INTENT.md` lists its SPECs with a State column, and nothing compares it with the front matter.
  On 2026-12-23 AH-I007 lists S09 as `approved` while it is `running`, and AH-I002 lists S08 as
  `approved` while it is `done`.
- The owner's answer 4: opencode works in small slices, starting in agent-harness.

## Scope

In:

1. **The task.** `spec_check.ts --all` fails, naming the SPEC and both values, when a row of an
   INTENT's SPECs table shows a state other than the one in that SPEC's front matter. Rows without a
   SPEC file are ignored. The same PR corrects the tables that differ.
2. **The path.** The owner's issue describes the task; opencode finds this SPEC with
   `exec_queue.ts next --agent opencode`, claims it, writes the code, and opens the PR as the bot
   identity with the label `exec:opencode` and links to the issue and this SPEC. Claude reviews it
   with the rubric; the owner merges it.

Out:

- The text of any SPEC, and any state in SPEC front matter.
- opencode in llm-homelab: its SPEC is written there after this pilot.
- Creating the bot identity.

## Done when

- [ ] **AC-1** A fixture INTENT with one wrong state fails `--all` and names the SPEC and both values;
      a matching table and a row with no SPEC file pass.
- [ ] **AC-2** `bun scripts/spec_check.ts --all` passes on the repo.
- [ ] **BC-1** Boundary check: the real PR was opened by an account other than the owner's, carries only
      the executor label `exec:opencode`, and its body links the issue and this SPEC.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I014-S05:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_check.test.ts AC-1 || exit 1
# AC-2
bun scripts/spec_check.ts --all || exit 1
# BC-1: PILOT_PR is this SPEC's PR, ISSUE the number of the owner's issue
gh pr view "$PILOT_PR" --json author -q .author.login | grep -vqx EduardoShibukawa || exit 1
bun scripts/exec_queue.ts label --pr "$PILOT_PR" || exit 1
gh pr view "$PILOT_PR" --json body -q .body | grep -qE "(#|issues/)$ISSUE\b" || exit 1
gh pr view "$PILOT_PR" --json body -q .body | grep -q 'S05-opencode-pilot.spec.md' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC lines | cloud | a real run, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I014-S01, AH-I014-S02, AH-I014-S03; needs_mac: false; priority: 2.

- **S01** gives the queue and the claim, **S02** the owner limits, **S03** the issue form.
- Starts after the owner's steps below.
- The corrected tables are in other INTENT folders, one line per wrong state.

## Size and risk

- Risk class: **medium**.
- 1 slice, the largest about 150 diff lines with tests.

Touch files:

- `scripts/spec_check.ts`
- `scripts/spec_check.test.ts`
- `intents/*/INTENT.md` (State column of the SPECs table)
- `intents/2026-12-23-executor-labels-github-hub/S05-opencode-pilot.spec.md` (state and closing commit)

## Steps the owner does by hand

1. Create the bot identity and give opencode's session its credential.
2. Open the issue with the form from S03.
3. Start opencode on the Mac.

## Risks and rollback

| Risk | What limits it |
|---|---|
| opencode weakens a check to pass | Claude reviews the diff with the rubric, and the owner merges |
| Every state change now needs the table too | the failure names the row and the value to write |
| The bot credential leaks into a log or a file | it stays in the `gh` login of that agent's session, and gitleaks runs on the PR |

Rollback: revert the PR; the tables go back to being checked by eye.

## Questions for the owner

None open. This SPEC rests on answers 4, 5 and 7 in the [INTENT](INTENT.md#open-questions).

Owner decision, 2026-12-23: this SPEC may be approved automatically when the judge passes it with no
open question in its text ([INTENT, Owner decisions](INTENT.md#owner-decisions)).
