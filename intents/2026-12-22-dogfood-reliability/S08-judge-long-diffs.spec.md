---
kind: spec
id: AH-I002-S08
intent: AH-I002
milestone: A3
title: "The cheap judge gives a verdict on long diffs"
state: approved
priority: 3
depends_on: [AH-I002-S07]
needs_mac: false
draft: S08-judge-long-diffs.draft.md
source: null
approval:
  by: coordinator      # delegated by the owner: SPECs that pass the judge are approved without him
  at: 2026-12-23T01:40:00Z
  spec_hash: 25d3829cae909c16bd805aeed251c50b6fee476e9ff0d609a2461b117daf9672
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
  quote: "2. Apeove sozinho se eles passarem no hudge nao precisa de mim"   # answer to item 2 of the coordinator's list: "Aprovar por hash as SPECs que passarem no judge." (cmsg_01UxSukBWj4nVfUtqr2oC2zE3EBHazPcm3vt6xGZ7uiJFM)
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 25d3829cae909c16bd805aeed251c50b6fee476e9ff0d609a2461b117daf9672
  at: 2026-12-22T22:13:53.095Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51183286733
pr: null
updated: 2026-12-23
---

# AH-I002-S08 — The cheap judge gives a verdict on long diffs

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.

## Why

JEV gave no usable verdict on diffs of about 1000 lines, so every large change needs the expensive judge (queue item A2d).

## Current state (evidence)

- Garbled or missing verdicts in several runs; useful findings on short diffs.
- The JEV client is an untracked helper outside git, so nobody can test or reproduce it.

## Scope

In:
- A committed bun adapter, `scripts/judge_cascade.ts`, that splits the diff by file into chunks of at most 300 lines and judges each one with a model on NVIDIA's OpenAI-compatible API (`https://integrate.api.nvidia.com/v1`). The model id and base URL are arguments; the default is the model the `Spec judge` workflow pins.
- Combine fail-closed: any `fail` is `fail`; any missing or invalid verdict is `escalate`; confidence is the minimum.
- A `judge:cascade` mise task usable as `WORKSHOP_JUDGE_CMD`.
- The key comes only from `OPENAI_API_KEY` in the environment: the NVIDIA key in the `openai-integration` environment (Q2).
- A manual workflow, `.github/workflows/judge-cascade-live.yml`: `workflow_dispatch` from `main` only, `contents: read`, environment `openai-integration`, the key passed to the live test step alone. It runs BC-1.

Out:
- Any paid model or paid fallback: only free models, so the spend is zero (Q1).
- A run on the owner's Mac.
- Replacing the System-2 judge on critical paths.
- Prompt tuning beyond structured output.

## Done when

- [ ] **AC-1** Chunks never exceed 300 lines and lose no diff line, for a diff of one file over 300 lines and for many small files.
- [ ] **AC-2** One failing chunk fails the whole; one unparsable or missing chunk verdict escalates; confidence is the minimum of the chunks.
- [ ] **AC-3** A planted key in `OPENAI_API_KEY` appears in no argv of a child process, no output and no error message, also when the API answers 401.
- [ ] **AC-4** The adapter refuses to start without a model id that names a free model in its allowlist, and the allowlist holds no paid model.
- [ ] **BC-1** Boundary check, the real model on NVIDIA's API from the manual workflow on `main`: a diff of at least 900 lines with one planted defect gets `fail` and names the planted file, in 3 of 3 runs.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
# check <test file> <AC ids>: the file passes and each id has a named test that really ran
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I002-S08:$ac " "$d/r.xml" || return 1; done
}
# AC-1 AC-2 AC-3 AC-4
check scripts/judge_cascade.test.ts AC-1 AC-2 AC-3 AC-4
# BC-1: only in the manual workflow on main, with the key from the openai-integration environment
if [ -n "${JUDGE_LIVE:-}" ]; then
  for i in 1 2 3; do JUDGE_LIVE=1 check scripts/judge_cascade.live.test.ts BC-1; done
fi
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | `Judge cascade live` workflow on `main` (`workflow_dispatch`), which runs the `BC-1` line with `JUDGE_LIVE=1` | cloud | `fail` with the planted file named, in 3 of 3 runs |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Dependencies and order

Front matter: depends_on: AH-I002-S07; needs_mac: false; priority: 3.

- S07 must be `done` first.
- Two deliveries: a new workflow can only be dispatched once it is on `main`, so slices 1 and 2 merge first, then BC-1 runs from `main` and its result goes to the SPEC's PR (the same order as AH-I006-S01).

## Size and risk

- Risk class: **critical (`mise.toml`, `.github/workflows/`)**.
- 2 slice(s), the largest about 260 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `scripts/judge_cascade.ts`
- `scripts/judge_cascade.test.ts`
- `scripts/judge_cascade.live.test.ts`
- `mise.toml`
- `.github/workflows/judge-cascade-live.yml`

## Verifier requirements (lessons L1-L9)

| Lesson | Requirement in this SPEC |
|---|---|
| L1 test names | Each AC and BC-1 has a test named `AH-I002-S08:<id> ...`, and the verifier reads the JUnit report to prove it ran. |
| L2 parallel runs | The verifier and each `check` call use a private short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per chunk; no verdict means escalate, never pass. |
| L4 real boundary | The `BC-1` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |

## Risks and rollback

| Risk | What limits it |
|---|---|
| A defect that spans two chunks is missed | Critical paths still go to System-2; BC-1 plants the defect in one file |
| The key leaks through the workflow log or argv | Only the live test step gets it; AC-3; the workflow runs only from `main` with read-only permissions |
| A paid model slips in | AC-4: an allowlist of free models with no paid entry; no paid fallback (Q1) |
| NVIDIA stops serving the default model | The model id is an argument; BC-1 fails and the SPEC goes to `blocked` with the error |

Rollback: unset `WORKSHOP_JUDGE_CMD` to turn it off; revert the PR to remove the adapter and the workflow.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q1 | Blocking: the judge model costs money per call. What is the limit? | (a) a monthly cap you name; (b) a cap per PR; (c) no paid judge | (b): it is easy to enforce in the adapter and bounds each change | (c) free models only for now, zero spend | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEC2pjofwrQnipxxMFr5AvRT, "Por hora somente free nao?" | Scope In (NVIDIA model), Out (no paid model), AC-4 |
| Q2 | Blocking: where does the live check get its key? | (a) you run it on your Mac; (b) a CI secret, `main` and manual runs only | (a): no new secret in CI | (b) the NVIDIA key already in `OPENAI_API_KEY` of the `openai-integration` environment; no new secret | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEC2pjofwrQnipxxMFr5AvRT, "Secret do openai no git e do nvidia né verdade" | Scope In (key, workflow), Gates (BC-1), AC-3 |
