---
kind: spec
id: AH-I007-S05
intent: AH-I007
milestone: P2
title: "Mac work only through the self-hosted runners"
state: running
priority: 1
depends_on: []
needs_mac: true
draft: S05-mac-via-runners.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T12:16:02Z
  spec_hash: 11ff3e2887ed80fb8ab93a64bb466ef3d0cac176b5d3aaad703ce1828f8c6845
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:931c1377-d6e7-4e96-bffd-b0d028cb9614   # the owner's standing rule (origin: human) in a Claude Code session on the owner's Mac, 2026-12-23 12:09:21 UTC; readable with list_events
  confirmed: session:session_01JM3DuUbCPyjfrfV17YHniW/event:7375abba-dc3c-461e-9645-263c6cf5a801   # 12:16:02 UTC, answering whether the rule covers owner_only SPECs: "eu nao quero que me preocupar com isso se não preciso altera esssas regras e avisa o DUET"
  quote: "se não tem nenhum pending question NAS SPECS, e FOI APROVADA pelo JUDGE, PODE APROVAR TUDO"
judge:
  verdict: ready_with_caveats
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 11ff3e2887ed80fb8ab93a64bb466ef3d0cac176b5d3aaad703ce1828f8c6845
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: true
pr: https://github.com/EduardoShibukawa/agent-harness/pull/133
updated: 2026-12-23
---

# AH-I007-S05 — Mac work only through the self-hosted runners

> **Draft.** The owner answered Q5 on 2026-12-22 (shared with S04) and no question blocks. Nothing
> here runs until the owner approves this SPEC by id and hash.

## Why

Covers the fifth done criterion of [AH-I007](INTENT.md). Mac work reaches the owner's machine two
ways today: `workflow_dispatch` on the `llmh-gpu` runner, which leaves a run, a log and a result
line; and commands typed into local terminals, which leave none and can wait unconfirmed (a typed
command stayed queued on 2026-12-22). One way, written in the process docs, with a helper that
dispatches and reads the result, makes every Mac job visible and queued.

## Current state (evidence)

- `llm-homelab` `agent-harness (Mac)` takes `ref`, `job` (`verify`, `doctor`, `dogfood`), `label`
  and dogfood inputs, and always runs on `llmh-gpu`, under the GPU lock, one job at a time.
- `engine (Mac GPU)` and `llmh bench (Mac GPU)` also run on `llmh-gpu`.
- agent-harness #81 and llm-homelab #23 add a light runner (`mac-light`), switched on per repo by
  the variable `MAC_LIGHT_RUNNER=self`, with a guard that keeps light jobs off running benches.
  The owner installs it; it is not installed yet.
- EXECUTOR.md "Runner do Mac": results come as `AH_MAC_RESULT {json}` or `LLMH_BENCH_SUMMARY
  {json}` in the log and in annotations, which a cloud session reads through the API; the run is
  found by its label in the run name. Every session writes that lookup by hand.
- `verify` and `doctor` do not need the GPU but wait in the GPU queue behind benches.

## Scope

In:

1. **Rule, in the process docs:** EXECUTOR.md "Runner do Mac" and llm-homelab
   `docs/ci-self-hosted-runner.md` say that work on the owner's Mac runs only as a
   `workflow_dispatch` job on `llmh-gpu` or `mac-light`; chat sessions and routines do not type
   into local terminals. Local orchestrator sessions (S06) run under their supervisor and send
   every Mac job through the runners too. The owner's own interactive use of the Mac is outside
   the rule.
2. **Light jobs off the GPU queue:** `agent-harness (Mac)` gains a `runner` input (`gpu` default,
   `light`). `verify` and `doctor` may take `light` when `MAC_LIGHT_RUNNER` is `self`; `dogfood`
   is refused on `light` (it needs the local model on the GPU). On `light` the job uses the bench
   guard of #23 and installs nothing.
3. **`scripts/mac_dispatch.ts`** in agent-harness, the one way sessions and rounds use the Mac:
   `run --workflow <file> --ref <spec branch> --label <label> [inputs]` checks the ref is a
   `spec/<id>` branch (or `main` for `doctor`), dispatches, finds the run by label, waits with a
   cap (default 2 hours, queue time included), and prints the result line from the annotations;
   exits 0 on a pass, 1 on a failed job, 2 on a timeout or a missing result line. The token comes
   from the environment (`GH_TOKEN`), never from an argument. `audit --days N` lists the runs on
   both Mac runners in the window by event and exits 1 on any event outside the rule.
4. **Docs:** EXECUTOR.md examples use `mac_dispatch.ts` instead of a raw `gh api` call.

Out:

- Installing runners, setting `MAC_LIGHT_RUNNER`, or anything on the Mac (owner).
- Moving `engine (Mac GPU)` or the bench (they need the GPU).
- Orca and other local tools the owner uses by hand.

## Done when

- [ ] **AC-1** `mac_dispatch.ts` sends the expected dispatch for each workflow and input set, and
      refuses a ref that is not `spec/<id>` (or `main` for `doctor`), with no request sent (tests
      with a fake `gh`).
- [ ] **AC-2** It finds the run by label among several, waits with backoff, and returns 0, 1 or 2
      for a pass, a failed job, and a timeout or a missing result line (fake `gh`).
- [ ] **AC-3** `agent-harness (Mac)` refuses `dogfood` with `runner=light`, and picks `mac-light`
      for `verify` only when `MAC_LIGHT_RUNNER` is `self` (workflow expression test with
      `actionlint` and a step-level check).
- [ ] **AC-4** EXECUTOR.md and `docs/ci-self-hosted-runner.md` state the rule of Scope 1 and name
      `mac_dispatch.ts`.
- [ ] **BC-1** Boundary check: a real `doctor` on `mac-light` and a real `verify` on `llmh-gpu`,
      both started by `mac_dispatch.ts`, return their `AH_MAC_RESULT` line.
- [ ] **BC-2** Boundary check: for 7 days, every run on either Mac runner in both repos has event
      `workflow_dispatch` or a PR event allowed by the runner rules (`engine (Mac GPU)`, the
      light-runner jobs of #81 and #23).

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S05:$ac " "$d/r.xml" || return 1; done
}
check scripts/mac_dispatch.test.ts AC-1 AC-2 || exit 1
# AC-3: LH is a checkout of llm-homelab at the delivery commit
actionlint "$LH/.github/workflows/agent-harness-mac.yml" || exit 1
grep -q "dogfood needs the GPU runner" "$LH/.github/workflows/agent-harness-mac.yml" || exit 1
# AC-4
grep -q 'mac_dispatch.ts' intents/EXECUTOR.md || exit 1
grep -q 'mac_dispatch.ts' "$LH/docs/ci-self-hosted-runner.md" || exit 1
# BC-1: LIGHT_RUN and GPU_RUN are the two run ids, recorded in the PR
for r in "$LIGHT_RUN" "$GPU_RUN"; do
  gh run view "$r" -R EduardoShibukawa/llm-homelab --log | grep -q 'AH_MAC_RESULT {' || exit 1
done
# BC-2: every Mac run in the window was dispatched or an allowed PR run
bun scripts/mac_dispatch.ts audit --days 7 || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | mac | real runs on both runners, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: true; priority: 1.

- **agent-harness #81 and llm-homelab #23** must be on `main`, and the owner must have installed
  the light runners and set `MAC_LIGHT_RUNNER=self`, before BC-1. Slices 1 to 3 do not wait.
- **llm-homelab #22** (dogfood serve build) touches `agent-harness-mac.yml`; slice 3 starts from a
  `main` that has it.
- **Q5** (dispatch token) is needed only when a workflow in agent-harness dispatches; sessions use
  their own token for BC-1.
- **S04** uses `mac_dispatch.ts` for its Mac gates.

## Size and risk

- Risk class: **critical** (edits a workflow that runs on the owner's Mac).
- 4 slices, the largest about 260 diff lines with tests.

Touch files:

- `scripts/mac_dispatch.ts`
- `scripts/mac_dispatch.test.ts`
- `tests/fixtures/mac_dispatch/` (recorded run and annotation JSON)
- `intents/EXECUTOR.md` ("Runner do Mac")
- llm-homelab `.github/workflows/agent-harness-mac.yml`
- llm-homelab `docs/ci-self-hosted-runner.md`
- `intents/2026-12-22-repo-process-automation/S05-mac-via-runners.spec.md` (state and closing commit)

## Cost

- Actions minutes: none billed (self-hosted runners and public repos).
- The light runner shares the Mac with benches; the guard of #23 keeps them apart.

## Risks and rollback

| Risk | What limits it |
|---|---|
| A light job skews a bench | the #23 guard in both directions |
| A dispatch runs code from a branch that is not an approved SPEC | the ref check in `mac_dispatch.ts` and the existing input validation in the workflow |
| A session waits forever on a queued Mac job | the cap and exit 2; the round reports and moves on |

Rollback: revert the workflow commit; every job goes back to `llmh-gpu`.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q5 | Shared with [S04](S04-executor-round-actions.spec.md#questions-for-the-owner): how does a workflow in agent-harness dispatch llm-homelab's Mac jobs? | (a) a fine-grained token for llm-homelab Actions only, in a `mac-dispatch` environment limited to `main`; (b) a llm-homelab workflow polls agent-harness | (a). Blocking only for S04's use; this SPEC's checks use the session's token | (a) a fine-grained token with Actions access to llm-homelab only, in a `mac-dispatch` environment limited to `main` | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE6in1AaWhy53q9adFo11YhR, "2 a 5 sim. a 1 me explique nao entendi" (yes to items 2 to 5 of the list in chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE8RCKHS88f6jLVTRzt3AEg3) | Dependencies and order |
