---
kind: spec
id: AH-I007-S02
intent: AH-I007
milestone: P0
title: "Review artifacts from a repo script"
state: running
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: S02-review-artifacts.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: 26d2fcf5699a992d54e35091a0cbbf3b41d7998ab6ece8d208e1cae8f30ceda3
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: 26d2fcf5699a992d54e35091a0cbbf3b41d7998ab6ece8d208e1cae8f30ceda3
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: https://github.com/EduardoShibukawa/agent-harness/pull/137
updated: 2026-12-23
---

# AH-I007-S02 — Review artifacts from a repo script

> **Draft.** No question is open. Nothing here runs until the owner approves this SPEC by id and
> hash.

## Why

Covers the second done criterion of [AH-I007](INTENT.md). SPEC-H80 §4 defines the `Review` and
`Fixes and decisions` artifacts, but publishing depends on each review session remembering the
REST call. On 2026-12-22 PRs merged without them, and a script that lives outside the repo
back-filled 28 PRs. A script in the repo, called by every reviewer, makes the step the same each
time and lets S03 call it from Actions.

## Current state (evidence)

- SPEC-H80 §4.2: `PUT /repos/{owner}/{repo}/pulls/{n}/artifacts/{name}` with `body`, `type`
  (`embedded_html` on every HTML write) and an explicit `commit_oid` (the REST API does not
  default to the head). A PUT by name updates only the caller's own artifact, so each name has one
  publishing identity. Static HTML only, no `<script>`.
- The back-fill published as `claude[bot]`; that is the identity every publisher must use.
- GitHub docs: the endpoint needs "Pull requests: write"; `429` means retry after the delay.
- The rubric comment is the merge signal (ADR-H13); SPEC-H80 §5 shortens it to verdict, score,
  reviewed SHA, top three findings and a pointer to the `Review` artifact.

## Scope

In:

1. **`scripts/pr_artifacts.ts`** (agent-harness, repo-agnostic):
   - `publish --repo <owner/name> --pr <n> --sha <sha> --name <name> --file <path>` with
     `name` one of `Intent`, `Verification`, `Review`, `Fixes and decisions`, `Bench A-B`;
     `commit_oid` is required for every name but `Intent`.
   - Refuses to publish when the file holds `<script>`, an external `src=`/`href=` in HTML, a
     home path, or a gitleaks finding (same config as CI); refuses a SHA that is not a commit of
     the PR.
   - Reads the PR head first: a SHA that is not the head is published with a first line
     "History: reviewed <sha>, head is <head>".
   - Retries `429` and `5xx` with the server's delay, three times, then exits 1.
   - `whoami` prints the login a token publishes as, so a caller can stop before a duplicate.
2. **`scripts/review_render.ts`**: from a scorecard JSON (scores per criterion with evidence,
   findings, fixes with reasons, verdict, reviewed SHA) renders `review.md`, `fixes.md` and the
   short PR comment of SPEC-H80 §5. One input, three outputs, so the comment and the artifacts
   never disagree.
3. **Docs:** `docs/review/RUBRIC.md` gains a "Publishing" section with the two commands;
   `intents/EXECUTOR.md` names `publish` for `Intent` and `Verification`. llm-homelab's rubric
   points to the same section.

Out:

- Running the review in Actions (S03).
- `Bench A-B` rendering (SPEC-H80 §7.4, llm-homelab `bench_report.py`); this script only
  publishes the HTML it is given.
- Any workflow permission change.

## Done when

- [ ] **AC-1** `publish` sends the documented request (method, path, `type`, `commit_oid`) for each
      name, and leaves `commit_oid` out only for `Intent` (tests with a fake API).
- [ ] **AC-2** `publish` refuses each planted file (script tag, external source, home path,
      gitleaks finding) and a SHA outside the PR, with a non-zero exit and no request sent.
- [ ] **AC-3** A non-head SHA gets the "History" first line; `429` is retried with the server's
      delay and gives up after three tries.
- [ ] **AC-4** `review_render.ts` gives a comment, `review.md` and `fixes.md` whose verdict, score
      and SHA match the scorecard, and fails on a scorecard missing a criterion.
- [ ] **BC-1** Boundary check, real API: one review of a real open PR publishes `Review` and
      `Fixes and decisions` pinned to its head SHA, and a second publish of the same name updates
      the same artifact: same id, and still one `Review` artifact on the PR.
- [ ] **BC-2** Boundary check: `whoami` on the token the chat review uses prints `claude[bot]`, the
      creator of the back-filled artifacts.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S02:$ac " "$d/r.xml" || return 1; done
}
check scripts/pr_artifacts.test.ts AC-1 AC-2 AC-3 || exit 1
check scripts/review_render.test.ts AC-4 || exit 1
grep -q 'pr_artifacts.ts publish' docs/review/RUBRIC.md || exit 1
grep -q 'pr_artifacts.ts publish' intents/EXECUTOR.md || exit 1
# BC-1: BC_PR is the reviewed PR, BC_SHA its head at review time, both recorded in this PR
gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_PR/artifacts" \
  -q ".[] | select(.name==\"Review\" and .commit_oid==\"$BC_SHA\") | .creator.login" | grep -qx 'claude\[bot\]' || exit 1
gh api "repos/EduardoShibukawa/agent-harness/pulls/$BC_PR/artifacts" \
  -q '[.[] | select(.name=="Review")] | length' | grep -qx 1 || exit 1
# BC-2
bun scripts/pr_artifacts.ts whoami | grep -qx 'claude\[bot\]' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary checks | block above, BC lines | cloud | real artifact on a real PR, linked in this PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

- **#74 (SPEC-H80)** and llm-homelab **#17** (rubric v3) should be on `main` first, so the
  "Publishing" section lands in the English rubric. If they are not, the section goes into the
  rubric as it is and #74 keeps it.
- S03 calls both scripts; S03 does not start before this SPEC is `done`.
- From approval on, the chat review uses `publish` instead of its own REST calls (Duet change,
  told to the coordinator in the PR report).

## Size and risk

- Risk class: **high** (scripts that write to GitHub).
- 3 slices, the largest about 280 diff lines with tests.

Touch files:

- `scripts/pr_artifacts.ts`
- `scripts/pr_artifacts.test.ts`
- `scripts/review_render.ts`
- `scripts/review_render.test.ts`
- `tests/fixtures/pr_artifacts/` (good and planted files, a scorecard)
- `docs/review/RUBRIC.md` (one section)
- `intents/EXECUTOR.md` (one paragraph)
- llm-homelab `docs/review/RUBRIC.md` (one pointer line)
- `intents/2026-12-22-repo-process-automation/S02-review-artifacts.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| Two identities publish the same name and the PR shows two `Review` tabs | `whoami` before every publish; BC-1 checks there is one |
| An artifact leaks infrastructure or a secret | the same gitleaks config as CI plus the home-path and script checks run before the request |
| An artifact for an old SHA is read as evidence for the head | the "History" line; SPEC-H80 §4.2.7 makes readers compare the pin |

Rollback: revert the PR; reviewers go back to calling the REST API by hand.

## Questions for the owner

None open.
