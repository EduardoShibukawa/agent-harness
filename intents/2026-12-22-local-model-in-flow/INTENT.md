---
kind: intent
id: AH-I008
title: "The local Qwen4 model joins the repo flow, gradually, within its limits and measured"
state: open            # open | aligning | active | done | dropped
priority: 3            # starts only after LH-I001 (M2b) is done
requested_at: 2026-12-22
source: "owner request of 2026-12-22 in the chat (cmsg_01UxSukBWj4nVfUtqr2oC2zEWY1opDfFDgVainZxB99WLc, relayed by the coordinator), drafted by Claude for the owner to confirm"
milestones:
  - id: L0
    title: "Plumbing: the local model is one more entry in the model config, off by default"
    specs: [AH-I008-S01]
  - id: L1
    title: "Shadow: local and cloud write the same executor slices, compared"
    specs: [AH-I008-S02]
  - id: L2
    title: "Live: eligible executor slices go local first, with fallback, metrics and rollback"
    specs: [AH-I008-S03]
  - id: L3
    title: "Second use: CI failure summaries for the executor round"
    specs: [AH-I008-S04]
updated: 2026-12-23
---

# AH-I008 — The local model in the repo flow

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> **Draft.** Every SPEC below is a sketch; only the owner approves a SPEC. Nothing here routes
> work to the local model before the entry gate passes.

## Goal

In the owner's words (2026-12-22): "quando o nosso modelo local com qwen4 tiver uma perfomance
legal para prod, podemos plugar em nosso fluxo de alguma forma levando em conta seus limites. E
ir validando o uso também".

Once the llm-homelab engine serving Qwen4 on the Mac meets its production targets, it takes
over low-risk, reversible work in the repo flow, one use at a time: first in shadow next to the
cloud model, then for real, with every round measured and an automatic way back.

## For whom

- The owner: less dependence on hosted models for routine work, and real use of the engine the
  llm-homelab repo builds, which is the best test it can get.
- The SPEC executor round (AH-I007-S04), which gets one more worker it can send a slice to.
- llm-homelab, which gets a steady stream of real agent sessions to measure.

## Context

- **The pilot worked.** AH-I001-S01 (done; the INTENT closes in #84) sent one slice of a
  SPEC to the local model (`local/llmh`, the llm-homelab `serve`) through the
  `agent-harness (Mac)` workflow on the `llmh-gpu` runner. In #79, 3 of 3 rounds passed the frozen verifier and touched only the
  slice's file; goal time 26 to 157 s, 1 to 2 turns, 22K to 94K prompt tokens per round
  (all measured from `goal.json`, not from the model). Round r2 was applied as written.
- **What the pilot found:** the default `LLMH_BATCH_CAP` of 2048 rejected the first agent
  request, so llm-homelab #22 starts the dogfood serve with a cap of 16,384, and r3 still hit it
  once; r3 passed its tests with code `mix format` rejects, so briefs now add the format check.
  AH-I001's context notes 8K to 16K tokens as the safe context for a local worker today.
- **The engine is not at its production targets yet.** LH-I001 (M2b, llm-homelab) owns them.
  Its S01 baseline ([report](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/benchmarks/2026-12-22-m2b-s01-baseline.md#target-table),
  targets confirmed by the owner on 2026-12-22) measured single-session decode at 49 tok/s in
  the batch path against a target of >= 96, and the 8x8k wall at 178 s against <= 80 s.
  LH-I001-S04 runs the final A/B, sets the session limit and writes the production preset.
- **LH-I002 (Qwen4 on the free Colab T4) is not a production path for this flow.** Its own
  constraints rule out a server inside Colab and anything scheduled; jobs run on demand and the
  runtime stops at the end of each job. It does not gate this INTENT (decision D1 below).
- **Model calls move into one file per repo.** AH-I007-S01 (approved, #86) creates
  `.github/models.yaml`, with a `dogfood_local` entry of provider `local`; its schema allows
  `nvidia`, `local` and, for `review` and `executor` only, `anthropic`.
- **Pieces this INTENT reuses rather than builds:** the run record of AH-I002-S04 (one record
  per goal run), the provider health check and fallback list of AH-I002-S05 (`--fallback`,
  switch on `auth`, `rate_limit`, `transport`, `http`), the executor round of AH-I007-S04 and
  the Mac-only-through-runners rule of AH-I007-S05. AH-I002-S04 and S05 are approved on `main`;
  AH-I007-S04 is approved and S05 aligned in #86 (checked 2026-12-23).
- **The judge stays elsewhere.** The SPEC judge of AH-I006 must be a model family other than
  the writer's and runs on NVIDIA's hosted API (AH-I007 Q6).

## Entry gate

No SPEC from S02 on may be approved, and no use may leave `mode: off`, until all of these hold.
Every number is the target LH-I001 already set; this INTENT adds none.

| # | Condition | Source of the number | How it is checked |
|---|---|---|---|
| G1 | INTENT LH-I001 is `done`, with the S04 decision "M2b ready" (with the documented session limit if only `pi-real8` misses, S04 Q2) | LH-I001-S04 Decision (A/B) | `state: done` in `intents/2026-12-22-m2b-prod-readiness/INTENT.md` on llm-homelab `main`, and the S04 report linked from it |
| G2 | `pi-real3` meets its targets in the S04 final A/B: single-session decode >= 96 tok/s; warm TTFT <= 1.0 s for +1K tokens; cold TTFT <= 8.5 s for 10K; >= 40 tok/s per slot at 3 slots | S01 target table | the S04 report's rows, 3 reps |
| G3 | Memory: swap does not grow over 3 x 64K sessions; 0 OOM and 0 stream errors, 400 only when the prompt does not fit | S01 target table | same report |
| G4 | The AGENTS.md gates are green on the runner, including the 20-task coding run (`bench/run_llmh.py`) | LH-I001-S04 item 2 | same report |
| G5 | The production preset from S04 is the one the dogfood job starts (not the pilot's cap of 16,384) | LH-I001-S04 item 4 | `agent-harness (Mac)` `job=dogfood` reads the preset from llm-homelab `main` |

The gate closes again if a later LH-I001 regression bench (8x8k, 44K) fails on llm-homelab
`main`: every use drops back to `shadow` until it passes (S03).

## Where the local model may work

| Use | Allowed | Why |
|---|---|---|
| Executor slices whose gates run in the cloud (agent-harness first) | yes, S02 then S03 | reversible: the patch lands on a `spec/<id>` branch, the CI and the review round judge it, and the pilot already did one |
| Summaries of a failing CI log for the executor round | yes, S04 | an input to the cloud model, never a decision |
| Executor slices with `needs_mac: true` gates (GPU parity, benches) | no, except E1 below | their gates need the same GPU the serve holds |
| SPEC judge (AH-I006), rubric review, merge decision, SPEC approval | never | the judge must be another family; review and merge decide what lands; approval is the owner's |
| Anything outside the disposable worktree, any secret, any push | never | AH-I001 constraints |

## Named exceptions

Each exception is scoped to the INTENT it names and changes nothing else here.

| # | Exception | Scope | Conditions | Owner's yes |
|---|---|---|---|---|
| E1 | The local model and a benchmark share the Mac GPU inside one job | only jobs of the autoresearch loop, AH-I011 ([#104](https://github.com/EduardoShibukawa/agent-harness/pull/104)), as its proposer (AH-I011-S02) | after this INTENT's entry gate; one job holds `/tmp/llmh-pack.lock` for its whole run and alternates: proposer `serve` up, proposal, `serve` down, then gates and bench, then repeat; never two LLM servers, and never the proposer and the bench at the same time; the job runs only under AH-I011's own schedule rule (one job of at most 60 min, at most one a night, Mac queue empty); the keep-or-revert decision is AH-I011's deterministic supervisor, never the model; merges of `autoresearch/*` PRs stay with the owner | chat:cmsg_01UxSukBWj4nVfUtqr2oC2zETBxKxRyn8hxXKNTScMdx2c, "2. Sim", answering item 2 of cmsg_01UxSukBWj4nVfUtqr2oC2zE5Q3X2SRVTVLuVwJxK6tMtC ("Modelo e benchmark na mesma GPU: abrir uma exceção ao AH-I008 só para este loop") |

## Done when

- [ ] The local model is an entry in each repo's `.github/models.yaml`, with `mode`
      (`off | shadow | live`), a named cloud `fallback`, `max_context_tokens` and
      `timeout_s`; the schema rejects provider `local` for `spec_judge` and `review`, and the
      config check fails on a workflow that sends a forbidden use to the local model. (S01)
- [ ] The entry gate is checked by a script, not by hand: it reads LH-I001's state and report
      on llm-homelab `main` and prints which of G1 to G5 hold, with links. (S01)
- [ ] Shadow: at least 10 executor slices ran on the local model and on the cloud from the same
      base; each pair has a run record with CI result on the shadow patch, a blind rubric
      verdict, scope check, time, tokens and fallback; a report compares them and states
      whether the promotion criteria hold. (S02)
- [ ] The owner said yes to promoting executor slices to `live`, by message in the chat. (S02)
- [ ] Live for 14 days in a row: every eligible slice went to the local model first; every
      round has its record; a slice with the Mac busy, the local model down or past its time
      budget finished on the cloud without anyone acting; a weekly digest is in
      [`LOG.md`](LOG.md). (S03)
- [ ] Automatic rollback proven: one drill (a planted failing slice) moves the use from `live`
      to `shadow` on its own, with the reason in the record and a message for the owner. (S03)
- [ ] The same path (shadow, owner's yes, live, rollback) done for CI failure summaries. (S04)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Entry gate | entry-gate script (S01) | cloud (API reads of llm-homelab) | G1 to G5 all hold |
| Each SPEC | its `Verifier` block and boundary checks | see SPEC | every command exits 0 |
| Model config | `model_config.ts check` (AH-I007-S01, extended by S01) | cloud | PASS on both repos |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| Local rounds | `agent-harness (Mac)`, `job=dogfood`, by `workflow_dispatch` | mac | one run record per round |

## Limits on every local run

- **One GPU job at a time** (E1 alternates inside one job and keeps this rule). The local run
  goes through the `llmh-gpu` runner by `workflow_dispatch` only (AH-I007-S05), under
  `/tmp/llmh-pack.lock`. It never queues behind a
  bench: if any Mac workflow (`engine (Mac GPU)`, `llmh bench (Mac GPU)`, `agent-harness (Mac)`)
  is queued or running, the round sends the slice to the cloud. The job itself takes the lock
  without waiting and exits with `busy` in seconds if it is held (for example by the owner's own
  `serve`).
- **Context.** A slice goes local only if its brief, the touched files and room for the answer
  fit in `max_context_tokens`, which starts at the session cap of the S04 production preset;
  otherwise it goes to the cloud. Slices stay pilot-sized: 1 to 2 files plus their test.
- **Time.** Past `timeout_s` the round cancels the run and falls back. The starting value comes
  from the shadow times in S02, not from a guess.
- **Fallback is automatic.** Mac busy, `busy` exit, failed health check, timeout, provider error
  (AH-I002-S05 kinds), or a patch that fails the frozen verifier or the scope check: the slice
  goes to the use's `fallback` entry in the same round. Every switch is in the run record.
- **The cloud still checks everything.** The local patch gets the same frozen verifier (with the
  format check), the scope check (no file outside the slice, no removed test, no weakened
  verifier, no masked warning), the PR's CI and the review round, as any cloud patch.

## Validation and promotion

- **Shadow first (S02).** The cloud writes the slice as today and its patch is the one applied.
  The local model writes the same slice from the same base; its patch is applied only in a
  scratch worktree, where the cloud runs the frozen verifier, the scope check and the repo's
  GPU-free CI commands, and the review round rates both diffs without knowing which is which.
- **Per round, from the harness and never from the model:** verifier and CI result, rubric
  verdict, scope violations, goal time, turns, tokens, fallback and its reason.
- **Promote to `live`** when, over at least 10 shadow pairs: the local verifier and CI pass
  rate is not lower than the cloud's on the same slices; the local side has no more
  "Bloqueado" verdicts than the cloud side; and there was no scope violation. Promotion is a
  change of `mode` that the owner says yes to in the chat (`docs/intent.md`: the owner approves
  promotions). The repo's merge rule still applies to that PR.
- **Back to `shadow` on its own, no approval needed** (the safe direction): any scope violation;
  two slices in a row whose local patch fails CI; the pass rate over the last 10 live rounds
  falls below the cloud's shadow rate; or the entry gate closes. The round writes the reason and
  tells the owner.
- **Reported, not a trigger:** if more than half of a week's eligible slices fell back, the
  weekly digest says so and why (the use is not really in use).

## Constraints

- Approval stays human, as `intents/README.md` says; no workflow writes `approval` or flips a
  use to `live`.
- The merge rule in `docs/intent.md` stays as it is; local patches meet it like any other.
- GPU rules of llm-homelab `AGENTS.md`: one GPU process, under the lock, release build, on AC
  power, no second LLM server.
- Public repos: no secrets, addresses, machine names, ports or home paths in any file, artifact
  or job log (the runner's `Machine name` line is the owner's recorded exception).
- Repo text in English; owner quotes stay verbatim.

## Non-goals

- Making the engine faster: that is LH-I001 and LH-I002.
- The Colab T4 as a serving backend for this flow (D1).
- The local model as judge, reviewer or merger, ever.
- Interactive use of the local model through `pi` or Orca (the owner's own use, not the repo
  flow).
- Slices whose gates need the Mac GPU, except E1.

## Assumptions

- LH-I001-S04 writes a production preset the dogfood job can start as is.
- AH-I007-S01, S04 and S05 and AH-I002-S04 and S05 land before S01 here; if one is dropped,
  S01 takes over the part it needs and says so.
- The runner keeps one job at a time, so "Mac busy" is visible from the run lists of the three
  Mac workflows.

## Decisions taken by default

The owner asked on 2026-12-22 to go with Claude's recommendations except for real blockers and
architecture decisions (chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK). These are
those recommendations; the owner can change any of them here.

| # | Topic | Decision |
|---|---|---|
| D1 | Which INTENT gates entry | LH-I001 (M2b, the Mac `serve`) only. LH-I002 is the free Colab T4, which cannot run a server or anything scheduled, so it cannot serve this flow |
| D2 | First use | executor slices in agent-harness whose gates run in the cloud, because the pilot already did one; llm-homelab slices of the same kind follow after 14 days live, in S03 |
| D3 | Shadow sample | at least 10 pairs before the promotion question, so one lucky or unlucky slice does not decide |
| D4 | When the owner's own `serve` is running | the local run does not share it; it exits `busy` and the slice goes to the cloud |
| D5 | Where round numbers live | the run record (AH-I002-S04) per round, as a job annotation the cloud reads by API; a weekly digest in `LOG.md` |
| D6 | Plumbing before the gate | S01 may run before the gate, with every local use at `mode: off`; only S02 on waits for the gate |
| D7 | Joining the owner's running `serve` as one of its sessions once M2b runs 3 at once (an architecture change to llm-homelab's one-GPU-process rule) | decided later, with S03's numbers after 14 days live; until then D4 holds. The owner asked not to be asked this now (chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEVWirjrccQakzw1VGoVdT2M, "sobre a outro pq ta me perguntando?"), so it follows this recommendation |

## Open questions

No question is open. Every choice so far is a default above (D1 to D7) or the owner's answer
recorded with its evidence (E1).

| # | Question | Options | Recommendation | Answer | Evidence | Incorporated in |
|---|---|---|---|---|---|---|

## SPECs

| SPEC | Title | State | Depends on |
|---|---|---|---|
| AH-I008-S01 | Local model entries in `models.yaml` (`mode`, `fallback`, limits), schema rules for forbidden uses, entry-gate script, `busy` exit and lock check in the dogfood job | sketch | AH-I007-S01, AH-I007-S05, AH-I002-S04, AH-I002-S05 |
| AH-I008-S02 | Shadow mode for executor slices: pairs from the same base, scratch-worktree checks, blind review, comparison report and the promotion question | sketch | S01, entry gate, AH-I007-S04 |
| AH-I008-S03 | Live executor slices: local first, fallback in the round, per-round records, weekly digest, automatic rollback and its drill; then llm-homelab slices | sketch | S02, owner's yes to promote |
| AH-I008-S04 | CI failure summaries for the executor round: shadow, promotion, live | sketch | S03 |
