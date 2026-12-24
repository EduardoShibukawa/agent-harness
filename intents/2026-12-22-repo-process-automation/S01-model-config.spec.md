---
kind: spec
id: AH-I007-S01
intent: AH-I007
milestone: P0
title: "One model config per repo, checked in CI"
state: running
exec: duet
priority: 2
depends_on: []
needs_mac: false
draft: S01-model-config.draft.md
source: null
approval:
  by: owner
  at: 2026-12-23T11:42:26Z
  spec_hash: cebb4d4bb53b6372bb2f2bc03d9717a1e6d782ce804e54019c6ffe8ae42aad3c
  evidence: session:session_01JM3DuUbCPyjfrfV17YHniW/event:3091235e-c560-4508-8754-33b2af3b4324   # the owner's own message (origin: human) in a Claude Code session on the owner's Mac; readable with list_events
  quote: "eu sou shibuka se as SPECS passaram no judge APROVE"
  rule: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEH36x7UavzaiGUKWWVJtES8
  delegation: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE4XFJz5Vbc5soFtZSUvg2FA
judge:
  verdict: ready
  family: nvidia
  model: nvidia/nemotron-3-ultra-550b-a55b
  rubric: "RUBRIC v3 §C"
  spec_hash: cebb4d4bb53b6372bb2f2bc03d9717a1e6d782ce804e54019c6ffe8ae42aad3c
  at: 2026-12-23T06:50:00Z
  findings: https://github.com/EduardoShibukawa/agent-harness/pull/86#issuecomment-7982685248
owner_only: false
pr: https://github.com/EduardoShibukawa/agent-harness/pull/136
updated: 2026-12-23
---

# AH-I007-S01 — One model config per repo, checked in CI

> **Draft.** The owner answered Q6 on 2026-12-22 (NVIDIA only, no OpenAI) and the answer is in the
> text. No question blocks. Nothing here runs until the owner approves this SPEC by id and hash.

## Why

Covers the first done criterion of [AH-I007](INTENT.md). On 2026-12-22 `Workshop live (OpenAI)`
sent an NVIDIA key to the OpenAI API because the endpoint was written into the workflow, and the
provider's error quoted part of the key into a public log (#80). The SPEC judge of AH-I006 pins its
model in its own workflow too. Each new workflow adds one more place to get this wrong.

## Current state (evidence)

- `.github/workflows/workshop-live.yml` sets `OPENAI_API_BASE` inline; #80 changes it to NVIDIA's
  OpenAI-compatible endpoint and adds `WORKSHOP_LIVE_MODEL`.
- llm-homelab #24 pins the judge model and codex version in `spec-judge.yml`; #78 Q2 chose that
  model.
- `.harness/config.yaml` `routing_overrides.pool_models` maps hkit roles to models for local agent
  routing. It has no endpoint or secret name and `llm-homelab` has no `.harness/config.yaml`.
- `llm-homelab` `agent-harness (Mac)` takes the dogfood model name as an input (default `llmh`).
- Owner decision (Q6, 2026-12-22): CI does not use OpenAI. Every hosted model call goes to NVIDIA's
  OpenAI-compatible API, the SPEC judge included. The NVIDIA key already lives in the
  `openai-integration` environment as `OPENAI_API_KEY`; the owner set the same environment up in
  `llm-homelab`.

## Scope

In:

1. **`.github/models.yaml`** in each repo, one entry per use: `provider`, `base_url`, `model`,
   `secret` (the secret's name, never its value), `environment`, and a one-line `why`. Uses
   today: `workshop_live` and `spec_judge` (provider `nvidia`, NVIDIA's OpenAI-compatible
   endpoint, secret `OPENAI_API_KEY` in `openai-integration`, Q6), `dogfood_local` (provider
   `local`, llm-homelab), and placeholders `review` and `executor` for S03 and S04, whose
   provider and model follow Q1 and Q8. The `spec_judge` model is the one AH-I006 picks among
   NVIDIA's models; this SPEC only gives it a place.
2. **`schemas/models_config.json`** (Draft 2020-12), the schema of that file. `provider` is one of
   `nvidia`, `local` and `anthropic` (the last only for `review` and `executor`, if Q1 keeps
   Claude); `openai` is not allowed (Q6).
3. **`scripts/model_config.ts`** in agent-harness, taking the repo root as an argument:
   - `get <use> <field>` prints one value, so a workflow step can export it;
   - `check` validates the file against the schema and scans `.github/workflows/*.yml` for a
     model endpoint (any `https://` URL with `/v1` or a known provider host), a `--model` or
     `model:` literal, or an `*_API_KEY` secret not named in the file; each hit fails with file
     and line. `localhost` and `127.0.0.1` are allowed only for a `local` provider, and an
     `api.openai.com` endpoint fails anywhere, in the file or in a workflow (Q6).
4. **Wiring:** `workshop-live.yml` reads `base_url`, `model` and `secret` through `get`; the CI
   `Lint` job runs `check`. In llm-homelab a step of `bench-scripts.yml` (GitHub-hosted, already
   runs on PRs) checks out agent-harness at a pinned SHA and runs `check` on this repo; #24, once
   rebased, reads its model from `get`.
5. **Secret names (Q6, Q13).** The file names the secrets as they exist today. If the owner renames
   them (Q13), only `models.yaml` changes. A workflow whose secret is empty fails early with a
   message naming the missing secret, never with a provider call.

Out:

- Cavaco's provider table and the local Workshop config (they serve local runs, not CI).
- hkit role routing in `.harness/config.yaml`.
- Creating or renaming secrets and environments (owner, Q13).
- Making codex or any other judge tool talk to NVIDIA's API (AH-I006, #78).

## Done when

- [ ] **AC-1** `model_config.ts check` passes on a good fixture repo and fails, naming file and
      line, for each planted defect: inline endpoint, inline model, unnamed `*_API_KEY` secret,
      loopback URL on a non-local provider, provider `openai` or an `api.openai.com` endpoint,
      file that breaks the schema.
- [ ] **AC-2** `model_config.ts get` prints the field for a known use and exits 2 for an unknown
      use or field.
- [ ] **AC-3** `check` passes on both repos' `main` after the wiring PRs, and runs in agent-harness
      `Lint` and llm-homelab `bench-scripts`.
- [ ] **BC-1** Boundary check: one real `Workshop live` run on `main` after the merge reads its
      endpoint and model from the file and passes, or fails only at the step that names a missing
      secret, with no provider call.

## Verifier

Run from the agent-harness root in bash. Every command must exit 0.

```sh
check() {
  f=$1; shift; d=$(mktemp -d)
  TMPDIR=$d bun test "./$f" --reporter=junit --reporter-outfile="$d/r.xml" || return 1
  if grep -q '<skipped' "$d/r.xml"; then return 1; fi
  for ac in "$@"; do grep -q "name=\"AH-I007-S01:$ac " "$d/r.xml" || return 1; done
}
check scripts/model_config.test.ts AC-1 AC-2 || exit 1
# AC-3
bun scripts/model_config.ts check --root . || exit 1
grep -q 'model_config.ts check' .github/workflows/ci.yml || exit 1
gh api repos/EduardoShibukawa/llm-homelab/contents/.github/workflows/bench-scripts.yml \
  -q .content | base64 -d | grep -q 'model_config.ts check' || exit 1
# BC-1: RUN_ID is the Workshop live run on main after the merge, recorded in the PR
gh run view "$RUN_ID" --json headBranch,workflowName -q 'select(.headBranch=="main" and .workflowName=="Workshop live (OpenAI)") | "ok"' | grep -qx ok || exit 1
gh run view "$RUN_ID" --log | grep -qE 'AH_MODEL_CONFIG use=workshop_live (ok|missing_secret)' || exit 1
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, BC line | cloud | the run on `main` is linked in the PR |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| PR CI | all checks on the head SHA, both repos | cloud | green |

## Dependencies and order

Front matter: depends_on: none; needs_mac: false; priority: 2.

- **#80** must be on `main` first: S01 moves its endpoint and model into the file.
- **llm-homelab #24** is rebased on top once S01 is on `main` (its model line moves to `get`).
- **AH-I006 (#78) and llm-homelab #24** pin the judge to an OpenAI model today. Under Q6 the judge
  runs on NVIDIA's API; those SPECs pick the NVIDIA model (a family other than Claude) and check
  that their judge tool works with that endpoint. This SPEC does not wait for them: `spec_judge`
  starts with the model #78 names, or with `TBD-AH-I006`, which `check` accepts only for that use.
- Two PRs: agent-harness (file, schema, script, tests, wiring), then llm-homelab (file and the
  `bench-scripts` step), both from branch `spec/ah-i007-s01`.

## Size and risk

- Risk class: **critical** (edits files under `.github/`).
- 3 slices, the largest about 250 diff lines with tests.

Touch files:

- `.github/models.yaml` (both repos)
- `schemas/models_config.json`
- `scripts/model_config.ts`
- `scripts/model_config.test.ts`
- `tests/fixtures/model_config/` (good and planted repos)
- `.github/workflows/workshop-live.yml`
- `.github/workflows/ci.yml` (one step in `Lint`)
- llm-homelab `.github/workflows/bench-scripts.yml` (one step)
- `intents/2026-12-22-repo-process-automation/S01-model-config.spec.md` (state and closing commit)

## Risks and rollback

| Risk | What limits it |
|---|---|
| The check flags a URL that is not a model endpoint | the pattern is narrow; a false hit is fixed in the pattern with a fixture, never with an ignore list |
| A workflow reads a wrong field and calls the wrong provider | `get` exits 2 on unknown names; the live workflow logs only `use`, `provider` and `model`, never the key |
| The file drifts between repos | each repo's file names only its own uses; the schema is one copy |

Rollback: revert the wiring commit; workflows go back to inline values.

## Questions for the owner

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|
| Q6 | The judge of #78 expects an OpenAI key in an `openai-integration` environment of llm-homelab. Do we create one with an OpenAI key? | (a) yes, a real OpenAI key for the judge; (b) no OpenAI: NVIDIA for every hosted model call, the judge included, with the environment that already holds the NVIDIA key | (a) at the time (the judge was planned on OpenAI) | (b) no OpenAI; NVIDIA for every hosted model call, the judge included, using the existing environment | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zE1q9B7D7xjvykWdb5orzado, "Ja fiz isso lembra? mas nao vamos usar openai, e sim nvidia" (answer to: create the `openai-integration` environment in llm-homelab with an OpenAI key) | Current state, Scope 1, Scope 2, Scope 3, AC-1, Dependencies |

## Decisions taken by default

These were non-blocking questions. The owner was told on 2026-12-22 that they follow the
recommendation unless the owner says otherwise, so they are design decisions of this SPEC, not open
questions. The owner can change any of them before approving; a change edits the text and
the hash.

| # | Topic | Decision |
|---|---|---|
| Q7 | Where the config lives | `.github/models.yaml` in each repo, one script in agent-harness; it is CI configuration and llm-homelab has no `.harness/config.yaml` |
| Q13 | Secret name | suggested, not required: the owner may rename the NVIDIA key to `NVIDIA_API_KEY` in a `nvidia-integration` environment limited to `main`; until then the file names `OPENAI_API_KEY` in `openai-integration`, and a rename changes only `models.yaml` |
