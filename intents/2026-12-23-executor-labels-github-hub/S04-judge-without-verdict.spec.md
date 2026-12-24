---
kind: spec
id: AH-I014-S04
intent: AH-I014
milestone: M1
title: "A judge with no verdict retries, falls back, and tells the owner"
state: approved
exec: duet
priority: 2
depends_on: [AH-I007-S08, AH-I014-S03]
needs_mac: false
draft: S04-judge-without-verdict.draft.md
source: null
approval:
  by: owner
  at: 2026-12-24T22:36:26Z
  spec_hash: dac4cdf3588e1615dbf3f7f4be57ae6c5789bbbd57708c610e218360829c9d92
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEQq1YAc8X5WjBQQsiodQyWb
  quote: "Aprove"   # reply to "Aprova a S04 e a S05 assim mesmo?" (cmsg_01UxSukBWj4nVfUtqr2oC2zER51ho8hh82m8vF2Airfocv)
judge:
  verdict: ready_with_caveats
  family: qwen
  model: qwen/qwen4-35b-a3b
  rubric: "RUBRIC v3 §C"
  spec_hash: dac4cdf3588e1615dbf3f7f4be57ae6c5789bbbd57708c610e218360829c9d92
  at: 2026-12-24T02:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/actions/runs/51494033476
owner_only: false
pr: null
updated: 2026-12-24
---

# AH-I014-S04 — A judge with no verdict retries, falls back, and tells the owner

## Why

Covers the INTENT's done criterion 9: a judge run with no verdict never approves a SPEC, and the owner
hears about it once. `exec: duet` because the judge has one owner task, in Duet.

`owner_only: false`: it adds no component or setting; the owner asked for exactly this behaviour in answer 6.

## Current state (evidence)

- A run ended with `timeout after 600s` and no verdict
  ([run 51397780921](https://github.com/EduardoShibukawa/agent-harness/actions/runs/51397780921)).
- AH-I007-S08 switches to a fallback model on a retired model only, and leaves timeouts out.
- EXECUTOR step 2.4 asks the session to try once more and then tell the owner. No script does it.
- `spec-judge.yml` allows 45 minutes for the job; each attempt has a 600-second limit.

## Scope

In:

1. **Order of attempts** in `spec_judge.ts`, after S08: the primary model; on a timeout, a server error
   or unreadable output, the primary once more; then the fallback once. A retired model still goes
   straight to the fallback, as in S08. The first readable answer is the verdict, and the result line
   lists the attempts and names the model that judged.
2. **No verdict.** When all attempts fail, the script prints `AH_SPEC_JUDGE_ERROR` with the attempts
   and exits 2. The SPEC stays in `judging`.
3. **Tell the owner once.** For a SPEC in a PR, a separate job in `spec-judge.yml` runs
   `owner_notice.ts` (S03) keyed by SPEC id and `spec_hash`: one comment that mentions the owner,
   names both models and links the run. That job has `pull-requests: write` and no model key; the
   judge job keeps its read-only permissions.
4. **Docs.** EXECUTOR step 2.4 describes this order.

Out:

- Which models are used, and the daily health check (AH-I007-S08).
- The rubric and the verdict rule.
- Any approval without a verdict: `spec_check.ts` already refuses it, and AC-2 keeps that tested.

## Done when

- [ ] **AC-1** With a fake codex: two failures then a fallback answer give a verdict that names the
      fallback; a first-retry success never calls the fallback; a retired model skips the retry.
- [ ] **AC-2** Three failures give exit 2, no result line and three attempts listed; a SPEC with an
      approval by the coordinator and no verdict fails `spec_check.ts`.
- [ ] **AC-3** The notice is posted once for two failed runs on the same hash, and the notice job has
      no access to the model key.
- [ ] **BC-1** Boundary check: the real script and the real codex binary, against a local server on
      `127.0.0.1` that never answers, end with exit 2 and three attempts, with a 5-second limit.
- [ ] **BC-2** Boundary check: one real run on `main` with an attempt limit too short to answer posts
      one owner notice on its PR, and a second such run posts none.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I014-S04:$ac " "$d/r.xml" || return 1; done
}
check scripts/spec_judge.test.ts AC-1 AC-2 BC-1 || exit 1
check scripts/spec_check.test.ts AC-2 || exit 1
check scripts/owner_notice.test.ts AC-3 || exit 1
bun -e 'const j=Bun.YAML.parse(await Bun.file(".github/workflows/spec-judge.yml").text()).jobs; const n=JSON.stringify(j.notice); process.exit(j.judge.permissions?.["pull-requests"]!=="write" && !n.includes("secrets.") && !n.includes("environment") ? 0 : 1)' || exit 1
# BC-2: NOTICE_PR had two failed runs on one hash, both linked in the PR
gh api --paginate "repos/EduardoShibukawa/agent-harness/issues/$NOTICE_PR/comments" -q '.[] | select(.user.login=="github-actions[bot]" and (.body|contains("ah-owner-notice:judge:"))) | .id' | wc -l | grep -qE '^ *1$' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC lines | cloud | a real run, linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: AH-I007-S08, AH-I014-S03; needs_mac: false; priority: 2.

- **AH-I007-S08** gives `fallback_model` and the switch this SPEC extends. S08's test that a timeout
  does not switch models is replaced here; its SPEC text is not edited.
- **S03** gives `owner_notice.ts`.
- S02 also edits `spec_judge.ts`; whichever runs second rebases.
- The workflow must be on `main` before BC-2, so the closing commit is a second PR.

## Size and risk

- Risk class: **critical**.
- 2 slices, the largest about 220 diff lines with tests.

Touch files:

- `scripts/spec_judge.ts`
- `scripts/spec_judge.test.ts`
- `scripts/spec_check.test.ts`
- `scripts/owner_notice.ts` (the judge key)
- `scripts/owner_notice.test.ts`
- `.github/workflows/spec-judge.yml`
- `intents/EXECUTOR.md`
- `intents/2026-12-23-executor-labels-github-hub/S04-judge-without-verdict.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| The fallback is weaker | S08 requires it to pass the self-test before it is named, and the result says who judged |
| Three attempts exceed the job limit | 3 × 600 seconds is 30 minutes, under the 45-minute limit |
| The notice job leaks the key | it runs outside the key's environment, and AC-3 checks that |

Rollback: revert the PR; S08's behaviour returns and a timeout again needs a person to retry.

## Questions for the owner

None open. This SPEC rests on answer 6 in the [INTENT](INTENT.md#open-questions).

Owner decision, 2026-12-23: this SPEC may be approved automatically when the judge passes it with no
open question in its text ([INTENT, Owner decisions](INTENT.md#owner-decisions)).
