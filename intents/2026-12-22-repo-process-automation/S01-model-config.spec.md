---
kind: spec
id: AH-I007-S01
intent: AH-I007
milestone: P0
title: "One model config per repo, checked in CI"
state: draft
priority: 2
depends_on: []
needs_mac: false
draft: S01-model-config.draft.md
source: null
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I007-S01 — One model config per repo, checked in CI

> **Draft.** Q6 is blocking. Nothing here runs until the owner approves this SPEC by id and hash.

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

## Scope

In:

1. **`.github/models.yaml`** in each repo, one entry per use: `provider`, `base_url`, `model`,
   `secret` (the secret's name, never its value), `environment`, and a one-line `why`. Uses
   today: `workshop_live`, `spec_judge`, `dogfood_local` (llm-homelab), and placeholders
   `review` and `executor` for S03 and S04, whose model the owner names at setup (Q8).
2. **`schemas/models_config.json`** (Draft 2020-12), the schema of that file.
3. **`scripts/model_config.ts`** in agent-harness, taking the repo root as an argument:
   - `get <use> <field>` prints one value, so a workflow step can export it;
   - `check` validates the file against the schema and scans `.github/workflows/*.yml` for a
     model endpoint (any `https://` URL with `/v1` or a known provider host), a `--model` or
     `model:` literal, or an `*_API_KEY` secret not named in the file; each hit fails with file
     and line. `localhost` and `127.0.0.1` are allowed only for a `local` provider.
4. **Wiring:** `workshop-live.yml` reads `base_url`, `model` and `secret` through `get`; the CI
   `Lint` job runs `check`. In llm-homelab a step of `bench-scripts.yml` (GitHub-hosted, already
   runs on PRs) checks out agent-harness at a pinned SHA and runs `check` on this repo; #24, once
   rebased, reads its model from `get`.
5. **Secret names (Q6).** The file names the split secrets; until the owner creates them, the
   live workflow fails early with a message naming the missing secret, never with a provider call.

Out:

- Cavaco's provider table and the local Workshop config (they serve local runs, not CI).
- hkit role routing in `.harness/config.yaml`.
- Creating or renaming secrets and environments (owner, Q6).

## Done when

- [ ] **AC-1** `model_config.ts check` passes on a good fixture repo and fails, naming file and
      line, for each planted defect: inline endpoint, inline model, unnamed `*_API_KEY` secret,
      loopback URL on a non-local provider, file that breaks the schema.
- [ ] **AC-2** `model_config.ts get` prints the field for a known use and exits 2 for an unknown
      use or field.
- [ ] **AC-3** `check` passes on both repos' `main` after the wiring PRs, and runs in agent-harness
      `Lint` and llm-homelab `bench-scripts`.
- [ ] **BC-1** Boundary check: one real `Workshop live` run on `main` after the merge reads its
      endpoint and model from the file and passes, or fails only at the step that names a missing
      secret (Q6 not done yet), with no provider call.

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
| Q6 | The `openai-integration` environment holds an NVIDIA key named `OPENAI_API_KEY`, and the judge of #78 needs a real OpenAI key there. How do we name them? | (a) you create `NVIDIA_API_KEY` in a new `nvidia-integration` environment (limited to `main`) for Workshop live, and put a real OpenAI key in `openai-integration` for the judge; (b) keep one environment and add `NVIDIA_API_KEY` beside `OPENAI_API_KEY`; (c) leave it as is | (a): one secret per provider, and the name says which provider it is. Blocking: the file must name the secrets you will create | | | |
| Q7 | Where does the config live? | (a) `.github/models.yaml` per repo, one script in agent-harness; (b) a new section of `.harness/config.yaml` | (a): it is CI configuration, and llm-homelab has no `.harness/config.yaml`. Non-blocking | | | |
