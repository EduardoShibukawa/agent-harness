---
kind: spec
id: AH-I007-S06
intent: AH-I007
milestone: P3
title: "Three-layer local orchestration with a context supervisor"
state: approved
exec: duet
priority: 1
depends_on: [AH-I007-S05]
needs_mac: true
draft: S06-local-orchestration.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T12:16:02Z
  spec_hash: 658ceb8d77d5fccd6508fb386159ea33db0acf092102637aa0f5c1ec1dc07faa
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:931c1377-d6e7-4e96-bffd-b0d028cb9614   # the owner's standing rule (origin: human) in a Claude Code session on the owner's Mac, 2026-12-23 12:09:21 UTC; readable with list_events
  confirmed: session:session_01JM3DuUbCPyjfrfV17YHniW/event:7375abba-dc3c-461e-9645-263c6cf5a801   # 12:16:02 UTC, answering whether the rule covers owner_only SPECs: "eu nao quero que me preocupar com isso se não preciso altera esssas regras e avisa o DUET"
  quote: "se não tem nenhum pending question NAS SPECS, e FOI APROVADA pelo JUDGE, PODE APROVAR TUDO"
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 658ceb8d77d5fccd6508fb386159ea33db0acf092102637aa0f5c1ec1dc07faa
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: true
pr: null
updated: 2026-12-23
---

# AH-I007-S06 — Three-layer local orchestration with a context supervisor

> **Draft.** The owner answered Q14, Q15 and Q24 on 2026-12-22 and the answers are in the text. No
> question blocks. Nothing here runs until the owner approves this SPEC by id and hash.

## Why

The owner's request of 2026-12-22, in the owner's words:
"no claude local ele nao limpa contexto sozinho, logo quanto maior o contexto mais caro fica".
A local Claude session keeps its whole history, so
every new turn pays again for everything before it. The general orchestrator in Orca runs for
hours, and the credit balance is close to its limit. The owner proposed three layers: a context
supervisor that restarts the general orchestrator with little context, a general orchestrator
that prioritizes and runs SPECs and improves the process, and a SPEC orchestrator that runs one
SPEC through dogfood and records what worked. This SPEC builds that and measures the saving.
The owner also asked to compare running SPECs from the chat (Claude Duet task threads) with
running them locally (Claude Code with Orca on the Mac), so the place where execution lives is
decided on numbers:
"podemos até comparar a execução no duet e no local com o claudinho e o orca".

## Current state (evidence)

- One long-lived general orchestrator session runs in Orca on the owner's Mac; nothing restarts
  it, and its transcript (read-only, Invariant 1) records the usage of every turn.
- `skills/orchestrate/SKILL.md` covers splitting a task into worker slices; it has no rule for
  when a session should end or what a new one reads first.
- The repos already hold the state a new session needs: SPEC front matter (`state`, `pr`,
  `depends_on`), open PRs and their checks, `intents/` and the task notes of each running SPEC.
  The owner first said no handoff file should be needed
  ("em nosso processo tudo deveria estar otimizado para nao precisar"), then, after a deleted
  worktree took a handoff file with it, chose a handoff file outside the worktree (Q24).
- AH-I002-S04 (#82) writes one record per dogfood goal run (`goal_run/1`: turns, tokens, status).
  This SPEC reads those records; it does not define its own.

## Scope

In:

1. **Context supervisor, no model (Q16).** `scripts/context_supervisor.ts`, called by
   the Claude Code `Stop` hook of the general orchestrator session (end of each turn). It reads the
   session's context size from the hook payload's transcript (read-only) and the SPEC boundary
   marker (below), and decides:
   - below the threshold and not at a boundary: nothing;
   - over the threshold of 120,000 tokens (Q15), or at a SPEC boundary with more than half the
     threshold used: it
     starts a fresh general orchestrator through the launcher, waits until the new session has
     written its first boot line, then asks the old one to stop. The old session is never stopped
     in the middle of a turn: the hook only runs between turns.
   Each decision is one line `AH_CONTEXT_SUPERVISOR {json}` (session id, context tokens, reason)
   in `.storage/orchestrator/supervisor.jsonl`. It writes no other file; the handoff is the general
   orchestrator's (Scope 2).
2. **Boot from the repos.** `skills/orchestrate/GENERAL.md`, the general orchestrator's prompt,
   starts every session by reading only: `docs/intent.md`, the SPEC queue (`state`, `priority`,
   `depends_on`, `pr`) of both repos, open PRs with their checks, and the newest run notes of each
   running SPEC. It ends each SPEC step by writing the boundary marker (one line in
   `.storage/orchestrator/boundary`) after the SPEC's PR or task notes hold what happened, and
   rewrites the handoff file `.storage/orchestrator/handoff.md` (Q24): at most 40 lines, with
   the SPECs in progress, the step each is on, open questions with where they are written, and
   anything promised to the owner. The repos stay the source of truth; a new session reads the
   handoff after the repo sources and trusts the repos where the two differ.
3. **General orchestrator (Q14).** Prioritizes SPECs, starts one SPEC orchestrator per SPEC, reads
   their process notes at the end of each SPEC, and turns repeated findings into INTENT drafts for
   the owner (never edits the process directly). Model (Q14): a mid-size model for routine steps;
   the largest model only for prioritizing the queue and hard calls.
4. **SPEC orchestrator.** `skills/orchestrate/SPEC.md`: runs one approved SPEC through dogfood
   (S05's `mac_dispatch.ts` for Mac jobs), one DRAFT task at a time, and ends with a "Process notes"
   section in the PR's `Verification` artifact: what slowed it, tools that failed, tokens and turns
   from the `goal_run/1` records, and one suggested change. Model: a mid-size model (Q17).
5. **Measurement.** `scripts/session_cost.ts` reads Claude Code transcripts read-only and prints,
   per session and per day: input tokens (fresh, cache write, cache read), output tokens, turns,
   and DRAFT tasks completed (from SPEC PR commits). It prints aggregates only, never paths, text or
   ids, as `AH_SESSION_COST {json}`. It runs on the Mac as an `agent-harness (Mac)` job
   (`job=session-cost`, light runner), so its numbers are in a run log.
6. **Duet versus local comparison.** The general orchestrator runs 3 DRAFT tasks from Claude Duet
   task threads and 3 locally under this setup, of the same size class (diff lines within 30% of
   each other, same risk class), in the same week. Per task it records: tokens and cost (Duet
   credit used, as Settings > Usage shows it before and after, read by the owner or the
   coordinator; plan usage from `session_cost.ts` locally), wall time from the first commit to a
   review-ready PR, the number of owner interventions (owner messages in the task thread or
   prompts typed in the local session), and quality (the first review verdict with the rubric,
   and whether all checks were green on the first push). `scripts/exec_compare.ts` renders that
   table and the per-side medians to Markdown and fails on a missing field; the result is
   published as the `Execution comparison` artifact on this SPEC's PR, with a one-line verdict:
   which side to use for which kind of task.
7. **Session rules, from the daily session analysis of 2026-12-22.** The supervisor and the two
   prompts enforce them:
   - **No small model for orchestration.** The supervisor refuses to launch a general or SPEC
     orchestrator whose configured model is in the small tier; a coordinator on a small model ran
     executor work for hours on 2026-12-22 and did not see red CI.
   - **Unique session titles.** The launcher names each session
     `<repo>/<role>/<spec id or "general">/<UTC start>` and refuses a title already in use.
   - **No session ends with an open question.** The supervisor does not stop a session whose last
     turn asked something unanswered; it logs `held: open_question` and retries at the next turn,
     unless the question is already written in the SPEC's PR or task notes.
   - **The owner's words, verbatim.** A message that reaches a local session from the chat layer
     acts only on the owner's words quoted with their message id; with no such quote, the session
     asks instead of acting (`GENERAL.md` and `SPEC.md`).
   - **State outside worktrees (Q24).** The handoff file, the supervisor's JSONL and the boundary
     marker live in the `.storage/orchestrator/` of the main checkout
     (`git rev-parse --git-common-dir`), never in a worktree, so deleting a worktree does not take
     them; a worktree deleted on 2026-12-22 took a handoff file with it.
8. **Launcher.** The supervisor starts sessions with one command set in
   `.harness/orchestrator.yaml` (`launch`, `stop`), so it does not depend on Orca's internals. Slice
   1 finds the right Orca command with the Orca session; the owner installs the hook (Mac setup).

Out:

- The chat layer and its routines (Duet).
- Workers inside a SPEC (dogfood with the local model, AH-I001).
- Changing how Orca works.

## Done when

- [ ] **AC-1** `context_supervisor.ts` gives the right decision for each fixture transcript: under
      the threshold, over it, at a boundary under and over half, a missing transcript (no action,
      warning line), and never acts while a turn is open.
- [ ] **AC-2** It starts the new session before stopping the old one, stops the old one only after
      the new one's boot line, and writes nothing but its JSONL line (fake launcher).
- [ ] **AC-3** `session_cost.ts` sums usage correctly on fixture transcripts and prints no path,
      message text, session id or user name (planted ones in the fixtures).
- [ ] **AC-6** The supervisor refuses a small-tier model and a duplicate title, holds a session
      whose last turn is an open question, and writes its state under the main checkout when
      called from a worktree; the handoff file survives deleting that worktree (fixtures and a
      temporary worktree).
- [ ] **AC-4** `GENERAL.md` lists only repo sources for the boot, and `SPEC.md` names the "Process
      notes" fields; `SKILL.md` links both.
- [ ] **AC-5** `exec_compare.ts` renders the table and medians from a fixture and exits 1 when a
      task misses any metric or a side has fewer than 3 tasks.
- [ ] **BC-1** Boundary check, cost: over 3 working days after the switch, the median input tokens
      (fresh plus cache write plus cache read) per completed DRAFT task are at least 40% lower than
      over the 3 working days before it, and completed DRAFT tasks per day drop by no more than 10%.
      Both windows come from `AH_SESSION_COST` runs linked in the PR.
- [ ] **BC-2** Boundary check, boot: across the restarts in that window, the median context of a
      new general orchestrator after its boot is under 40,000 tokens, and no restart lost a SPEC
      step (each running SPEC's next step after a restart matches its PR or task notes).
- [ ] **BC-3** Boundary check, comparison: the `Execution comparison` artifact on this SPEC's PR
      holds 3 Duet and 3 local tasks with every metric filled, pinned to the PR head.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S06:$ac " "$d/r.xml" || return 1; done
}
check scripts/context_supervisor.test.ts AC-1 AC-2 AC-6 || exit 1
check scripts/session_cost.test.ts AC-3 || exit 1
check scripts/exec_compare.test.ts AC-5 || exit 1
# AC-4
grep -q 'GENERAL.md' skills/orchestrate/SKILL.md && grep -q 'SPEC.md' skills/orchestrate/SKILL.md || exit 1
grep -q '^## Process notes' skills/orchestrate/SPEC.md || exit 1
grep -q 'message id' skills/orchestrate/GENERAL.md && grep -q 'message id' skills/orchestrate/SPEC.md || exit 1
# BC-1 and BC-2: BEFORE_RUN and AFTER_RUN are the two session-cost runs, recorded in the PR
for r in "$BEFORE_RUN" "$AFTER_RUN"; do
  gh run view "$r" -R EduardoShibukawa/llm-homelab --log | grep -o 'AH_SESSION_COST {.*}' | sed 's/^AH_SESSION_COST //' > "/tmp/cost-$r.json" || exit 1
done
bun scripts/session_cost.ts compare "/tmp/cost-$BEFORE_RUN.json" "/tmp/cost-$AFTER_RUN.json" \
  --min-saving 0.40 --max-throughput-drop 0.10 --max-boot-tokens 40000 || exit 1
# BC-3: PR_NUM is this SPEC's PR; the artifact must be pinned to its head
head=$(gh api "repos/EduardoShibukawa/agent-harness/pulls/$PR_NUM" -q .head.sha)
gh api "repos/EduardoShibukawa/agent-harness/pulls/$PR_NUM/artifacts" \
  -q ".[] | select(.name==\"Execution comparison\" and .commit_oid==\"$head\") | .name" | grep -qx 'Execution comparison' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | `agent-harness (Mac)` `job=session-cost`, then `compare`; the comparison artifact | mac and cloud | numbers above, runs and artifact linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S05; needs_mac: true; priority: 1.

- **S05** gives the runner path the SPEC orchestrator and the `session-cost` job use, and its rule
  is narrowed here: chat sessions and routines never type into local terminals; the owner's local
  orchestrators of this SPEC run under the supervisor and send Mac jobs through the runners.
- **AH-I002-S04** (#82) gives the `goal_run/1` records the SPEC orchestrator reads. Without it the
  "Process notes" take tokens from the transcript only.
- **Owner setup (Mac):** install the `Stop` hook for the general orchestrator session and set the
  launcher command; both are listed in `GENERAL.md`.
- The "before" window of BC-1 starts when this SPEC is approved, so the baseline is measured on
  today's setup before slice 4 switches it.

## Size and risk

- Risk class: **high** (scripts that start and stop local sessions; a workflow job on the Mac).
- 7 slices, the largest about 260 diff lines with tests.

Touch files:

- `scripts/context_supervisor.ts`
- `scripts/context_supervisor.test.ts`
- `scripts/session_cost.ts`
- `scripts/session_cost.test.ts`
- `scripts/exec_compare.ts`
- `scripts/exec_compare.test.ts`
- `tests/fixtures/orchestrator/` (synthetic transcripts and hook payloads)
- `skills/orchestrate/SKILL.md`
- `skills/orchestrate/GENERAL.md`
- `skills/orchestrate/SPEC.md`
- `.harness/orchestrator.yaml`
- llm-homelab `.github/workflows/agent-harness-mac.yml` (`session-cost` job)
- `intents/2026-12-22-repo-process-automation/S06-local-orchestration.spec.md` (state and closing commit)

## Cost

- Actions minutes: none billed (light runner on the Mac).
- Model: the point of this SPEC is fewer tokens. The supervisor uses no model; the boot reads a
  short, fixed set of sources.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A restart loses work in progress | the hook runs only between turns; the old session stops only after the new one booted; BC-2 checks every running SPEC's next step |
| The new session boots with too much context | the boot reads a fixed list; BC-2 caps it at 40,000 tokens |
| The cost script leaks private text into a public log | aggregates only; AC-3 plants paths, text and ids in the fixtures |
| The saving is smaller than hoped | BC-1 fails, the SPEC stays `running`, and the general orchestrator writes what it found for the owner |

Rollback: remove the `Stop` hook; the general orchestrator runs as today.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q14 | Which model runs the general orchestrator? | (a) a mid-size model for routine steps, and the largest model only for prioritizing the queue and hard calls; (b) the largest model for everything, as in your message | (a): most of its turns are reading state and dispatching, where a mid-size model is enough and costs much less. Blocking: your message named the largest model | (a) a mid-size model for routine steps, the largest only for prioritizing the queue and hard calls | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEGyuuHBgx7DFRfGLJcvw52S, "Pode seguir as 4" (yes to the four recommendations listed in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEFChBqa3CxeQzFrJvSkGsdP) | Scope 3 |
| Q15 | When does the supervisor restart the general orchestrator? | (a) when its context passes 120,000 tokens, or at the end of a SPEC step once it passes 60,000; (b) every hour, as in your message | (a): the cost grows with context, not with time; a quiet hour costs little and a busy half hour costs a lot. Blocking: your message suggested hourly | (a) restart past 120,000 tokens of context, or at the end of a SPEC step past 60,000 | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEGyuuHBgx7DFRfGLJcvw52S, "Pode seguir as 4" (yes to the four recommendations listed in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEFChBqa3CxeQzFrJvSkGsdP) | Scope 1 |
| Q24 | Do local orchestrators keep a handoff file, and where? | (a) no handoff file: a new session boots from the repos (Scope 2), and only the supervisor's JSONL and boundary marker are kept, in the main checkout's `.storage/orchestrator/`; (b) a handoff file too, in the main checkout's `.storage/orchestrator/`; (c) a handoff file in a folder outside every repo | (a): your earlier message said the process should not need a handoff; the main checkout survives worktree deletion. Blocking | (b) a handoff file, outside any worktree: in the main checkout's `.storage/orchestrator/`, which deleting a worktree does not touch | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zETKjnN1uNSb6QSqGrmgv9SC, "Sim, fora do worktree" (answer to: do you want the orchestrators' handoff in a file, and if so outside the worktree, in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE45KzbucQjZ2RmVtv3ascpg) | Current state, Scope 1, Scope 2, Scope 7, AC-6 |

## Decisions taken by default

Non-blocking questions, taken as recommended unless the owner says otherwise before approving;
a change edits the text and the hash.

| # | Topic | Decision |
|---|---|---|
| Q16 | Supervisor model | none: a script in the `Stop` hook; the decision is a number against a threshold |
| Q17 | SPEC orchestrator model | a mid-size model; it follows a SPEC and a DRAFT already written |
