---
kind: spec
id: AH-I002-S07
intent: AH-I002
milestone: A3
title: "Close the open caveats of the fail-closed judge"
state: approved
priority: 3
depends_on: [AH-I002-S06]
needs_mac: false
draft: S07-judge-caveats.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 7939a8d0b70a245979e45d97121a1e5372a518efb0f1b4eb94b294407407e160
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 7939a8d0b70a245979e45d97121a1e5372a518efb0f1b4eb94b294407407e160
  at: 2026-12-22T22:11:52.242Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51182961623
pr: null
updated: 2026-12-23
---

# AH-I002-S07 — Close the open caveats of the fail-closed judge

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

The review of PR #65 accepted the judge with caveats, and one low finding stayed open (queue items A2b/D6h and A2e).

## Current state (evidence)

- `workshop.demo.ex` writes `validator_model: google/judge` in every verdict, whatever judged. It also passes `--model`, the author's model, to the judge as the judge's model.
- The author's family comes from `design_agent_model`, which the design model writes about itself.
- The family is the text before the first `/`. `openrouter/nvidia/x` counts as `openrouter`, so an NVIDIA judge could approve an NVIDIA design.
- `JudgeGate` accepts a PASS from the author's own family when any other verdict comes from another family.
- `depends: false` in a design packet becomes an empty list, because of `task_task[:depends] || []`.
- The judge's stderr is mixed into its stdout. Checked on 2026-12-22 on `main`: one harmless stderr line turns a valid `pass` into "not parsable". The raw output then goes into the reason, not redacted and without a limit.
- Both examples in the `Pipeline.Judge` docs fail. `hkit-judge pr` rejects the input path (exit 2) and prints a PR scorecard, not a verdict; `codex exec --json` prints an event stream.
- SPEC-H74 (`delivery_note`) and `docs/INDEX.md` still say `Pipeline.Judge` always passes.

## Scope

In:
- The judge command must name its model: a string `model` in its JSON. Without it the result is `:escalate`. The verdict and `validator_model` carry that name.
- The family is the path segment before the last one (`openrouter/nvidia/x` and `nvidia/nvidia/x` are `nvidia`). A name without `/` has no known family. One function in `DesignPacket` does this for the judge, the gate and the packet; the private copy in `JudgeGate` goes away.
- `Judge.judge/2` takes `author_model:`. The same family, or an unknown one on either side, is `:escalate`. `JudgeGate` asks that the PASS itself comes from another family.
- In the demo, `design_agent_model` is the model that was really called, not the packet's own claim.
- A `depends` that is present and not a list is an invalid packet, `null` too. A missing one stays an empty list. The process-dictionary shortcut (`:cavaco_raw`) goes away.
- Stdout and stderr are read apart; only stdout is parsed. When the judge exits non-zero, times out or prints something unusable, the reason holds the end of its stderr. Every reason is redacted (`Cavaco.Secrets.redact/2` with the environment key) and at most 500 characters. The timeout still kills the whole process group.
- The docs of `Pipeline.Judge` drop both examples and state the contract: last argument, stdout JSON with `verdict`, `confidence`, `reason` and `model`. `delivery_note` of SPEC-H74 becomes `Judge is fail-closed; other parts are still stubs`, and `mise run spec-status:write` updates the index.

Out:
- A judge that calls a model, and long diffs (S08).

## Done when

- [ ] **AC-1** The verdict carries the model the judge named. No name, the author's family or an unknown family escalates, with `openrouter/` in front too. A PASS from the author's family does not open the gate.
- [ ] **AC-2** `depends: false` and `depends: null` are rejected before the judge starts; a missing `depends` is accepted.
- [ ] **AC-3** A valid verdict survives noise on stderr. When the judge exits non-zero, times out or prints garbage, the reason has the last stderr line, is at most 500 characters and holds no planted key.
- [ ] **AC-4** A demo run records the judge's real model as `validator_model`, and a packet that lies about its own model does not pass a judge of the same family.
- [ ] **AC-5** `docs/INDEX.md` and `docs/apps/` no longer say that the judge always passes (dated reports keep their text), and the status index is up to date.
- [ ] **BC-1** Boundary check: a real judge process that also writes to stderr passes for another family and escalates for the same one.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# ran <AC> <app dir> <mix test args>: exits 0, and a test named "AH-I002-S07:<AC> ..." ran and passed
ran() { ac=$1; app=$2; shift 2
  (cd "$app" && mix test --trace "$@") 2>&1 | tee "$TMPDIR/$ac.log"
  grep -Eq "AH-I002-S07:$ac .*\([0-9.]+ms\)" "$TMPDIR/$ac.log"; }

O=projects/orchestrator
P=test/workshop/pipeline/judge_test.exs
ran AC-1 $O $P test/workshop/intent/judge_gate_test.exs
ran AC-2 $O test/workshop/demo_test.exs
ran AC-3 $O $P
ran AC-4 $O test/workshop/demo_test.exs
(cd $O && mix test test/workshop/intent)
# AC-5
if grep -rnE 'Judge.? always passes' docs/INDEX.md docs/apps; then exit 1; fi
if grep -nE 'hkit-judge|codex exec' $O/lib/workshop/pipeline/judge.ex; then exit 1; fi
if grep -n 'cavaco_raw' $O/lib/mix/tasks/workshop.demo.ex; then exit 1; fi
bun scripts/spec_status.ts
# BC-1: a real process, outside the test suite
J="$TMPDIR/judge"
cat > "$J" <<'EOF'
#!/bin/sh
echo "Resolved 3 packages" >&2
echo '{"verdict":"pass","confidence":0.9,"reason":"ok","model":"google/judge-x"}'
EOF
chmod +x "$J"
(cd $O && J="$J" mix run -e '
  judge = fn author -> Workshop.Pipeline.Judge.judge(%{}, command: System.fetch_env!("J"), author_model: author) end
  %{verdict: :pass, model: "google/judge-x"} = judge.("openrouter/nvidia/a")
  %{verdict: :escalate} = judge.("openrouter/google/b")')
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC-1` line | cloud | `pass` with the judge's model for another family, `escalate` for the same family |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S06; needs_mac: false; priority: 3.

- S06 must be `done` first: both edit `workshop.demo.ex`.
- S08 starts after this SPEC.

## Size and risk

- Risk class: **critical (edits a file under `docs/apps/*/specs/`)**.
- 2 slice(s), the largest about 270 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `projects/orchestrator/lib/workshop/pipeline/judge.ex`
- `projects/orchestrator/lib/workshop/intent/design_packet.ex`
- `projects/orchestrator/lib/workshop/intent/judge_gate.ex`
- `projects/orchestrator/test/workshop/pipeline/judge_test.exs`
- `projects/orchestrator/test/workshop/intent/judge_gate_test.exs`
- `projects/orchestrator/lib/mix/tasks/workshop.demo.ex`
- `projects/orchestrator/test/workshop/demo_test.exs`
- `docs/apps/workshop/specs/SPEC-H74-workshop-v2-owner-layer.md`
- `docs/INDEX.md`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `AH-I002-S07:AC-n ...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
| L2 parallel runs | The verifier exports one private, short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC-1` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |
| L15 judge runs | The judge runs with the hkit stop gate off, in a checkout where it cannot overwrite verdicts or baselines. |

## Risks and rollback

- A stricter family check can escalate more often; that is the safe direction.
- A judge command that does not name its model now escalates. The adapter of S08 must print `model`; the fake judges in the two test files get one.
- The boundary check uses a real process but no real model: no judge command in the repo gives this kind of verdict today (see Q1).
- S06 must be `done` first: both edit `workshop.demo.ex` (600 lines; the limit is 750).
- Revert to roll back.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | The old draft promised a check with the documented judge command, but that command cannot judge a design packet. When does a real model judge first run through `Pipeline.Judge`? | (a) in S08, which adds the first committed judge adapter; (b) here, with a small extra adapter and a live check on your Mac | (a): one adapter instead of two, and S07 stays free of keys and cost | (a) | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK, "Vamos com suas sugestõe sempre" | Scope Out (the model judge is S08) |
