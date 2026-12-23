---
kind: intent
id: AH-I011
title: "Time-budgeted autoresearch loop: one file, a frozen contract, keep or revert"
state: active          # open | aligning | active | done | dropped
priority: 3            # the cloud supervisor (S01) competes with nothing; the Mac part is LH-I003 (priority 4)
requested_at: 2026-12-22
source: "owner draft INTENT pasted in the chat on 2026-12-22 (cmsg_01UxSukBWj4nVfUtqr2oC2zEFYxD84Jm3H7vuGmf9wuuTw), with 'nao assuma como verdade e sim intents e se fazem sentido' (cmsg_01UxSukBWj4nVfUtqr2oC2zELJfWD4Q1M45ypgFX1iYTMa) and 'ambos intents sao para os 2 repos' (cmsg_01UxSukBWj4nVfUtqr2oC2zECqTLgPoosAxiN28Aesi5LL); checked against both repos and narrowed by Claude for the owner to confirm"
milestones:            # only group SPECs, for progress summaries
  - id: R0
    title: "Supervisor proven in the cloud, no model, no GPU"
    specs: [AH-I011-S01]
  - id: R1
    title: "llm-homelab calibration on the Mac runner, no model"
    specs: [LH-I003-S01, LH-I003-S02]
  - id: R2
    title: "Local model as the proposer, after the AH-I008 entry gate"
    specs: [AH-I011-S02, LH-I003-S03]
  - id: R3
    title: "Skill and prompt targets in agent-harness, once an eval set exists"
    specs: [AH-I011-S03]
updated: 2026-12-22
---

# AH-I011 — Time-budgeted autoresearch loop (keep or revert)

> Read with [`docs/intent.md`](../../docs/intent.md) (direction, merge rule, `pause`, secrets
> rule), [`intents/README.md`](../README.md) and [`intents/EXECUTOR.md`](../EXECUTOR.md).
> The llm-homelab half is
> [LH-I003](https://github.com/EduardoShibukawa/llm-homelab/blob/main/intents/2026-12-22-autoresearch-kernels/INTENT.md).
> **Draft.** Every SPEC below is a sketch; only the owner approves a SPEC.

## Goal

From the owner's draft (2026-12-22): turn performance work on the engine, and later on
prompts and skills, into an unattended loop of marginal cost near zero, ruled by four
primitives: a **frozen contract** (`program.md`), a **one-file mutation surface**, a **fixed
time budget** per experiment and a **binary git decision** (keep or revert). Inspired by
`karpathy/autoresearch`.

This INTENT owns the part both repos share: the supervisor, the contract schema and the
decision rule. LH-I003 owns the llm-homelab targets, the Mac job and the promotion of a gain.

## For whom

- The owner: measured, reviewable gains that arrive as a draft PR with a ledger of what was
  tried, without watching the Mac.
- llm-homelab: a steady, cheap stream of small kernel experiments under the existing parity
  rules.
- agent-harness: a second user of the same loop for skills and prompts (R3).

## Context

**What the owner's draft gets right, checked in the repos on 2026-12-22:** the GPU lock
(`lockf -k /tmp/llmh-pack.lock`), the AC check (`pmset -g batt`, already in
`.github/scripts/machine_state.sh` of llm-homelab), `make gate TEST=<target>`,
`bench/decode_bench/run_decode.py` (metric `decode_tok_s`), the `llmh-kernel-parity` skill
(rules and gate list, not a command), `docs/benchmarks/ratchet.json`, `hkit verify --diff`,
`hkit dream eval`, the Silver/Gold layers, OKF (SPEC-H78) and the M3 Max with 48 GB. One-file
surfaces exist: the engine loads its kernels from `.metal` files with `include_str!` and
compiles the MSL at startup, and 17 kernel files are between 4 and 15 KB.

**What does not hold as written:**

| Draft claim | Found |
|---|---|
| 0.5% gain threshold against the stored best | The benches are much noisier: per-request decode varies ±8%, GPU clocks moved between 948 and 1276 MHz across servers, and a 1.5–2% effect did not separate from noise except as a paired A/B ([idxo](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/benchmarks/2026-12-17-idxo-decode.md), [idxp](https://github.com/EduardoShibukawa/llm-homelab/blob/main/docs/benchmarks/2026-12-17-idxp-decode-ttft.md)). A 0.5% bar against a stored number keeps noise. |
| The loop updates `best_metric` in `ratchet.json` | The ratchet belongs to the owner (llm-homelab `AGENTS.md` rule 5); new numbers go to `ratchet_pending/`. |
| 300 s per iteration for release build, parity gates and decode bench | Not measured. The existing A/B job builds one binary and runs 3 reps per side with a 240 min job limit; a paired run of two binaries plus the mandatory gates is unlikely to fit 5 min. R1 measures it. |
| Hard gate includes `hkit verify --diff` on llm-homelab | llm-homelab has no `.harness/config.yaml`, so `hkit verify` fails closed there. The scope check belongs to the supervisor instead. |
| Mutation target "a module in `model/`" | The `model` crate is the CPU oracle and is never edited by Metal slices (llm-homelab rule 4). |
| Skill target `.claude/skills/*.md` in agent-harness, scored by `hkit dream eval` against `answer-key.md` | agent-harness skills live in `skills/`. `hkit dream eval` counts answer-key markers found as substrings in one `output.md` (trivial to game), requires the legacy `harness.yaml` that this repo no longer has, and no answer key exists in either repo. |
| "2 minutes per iteration against Silver/Gold traces" | No such eval exists; running a skill needs a model, so the score is not deterministic. |
| Thermal pause on Heavy/Critical | No runner job checks it today. Readers without `sudo` exist in llm-homelab: `bench/tools/gpufreq.py` samples GPU clock and power, and `bench/tools/ab_v14d.py` records `pmset -g therm`. `powermetrics` needs `sudo`, which the runner does not have. |
| 10–12 experiments an hour, overnight | The Mac is reached only through the one-job-at-a-time `llmh-gpu` runner, M2b (LH-I001) has priority on it, and the channel runs no continuous unattended sessions on the Mac. |
| A local model proposes kernel mutations | AH-I008 (draft, #90) keeps the local model out of the flow until M2b is done (S01 baseline: 49 tok/s single-session decode against a target of 96; the AH-I001 pilot did single-file Elixir slices with 8K–16K tokens of safe context), and bars it from slices whose gates need the Mac GPU. The attention and indexer kernel files are 25–100 KB, above that context. |

**Pieces this INTENT reuses:** the dogfood job's disposable worktree, frozen verifier and scope
check (AH-I001), the `agent-harness (Mac)` job pattern (tokenless runner, results as a log line
and a base64 patch read by the cloud), and the machine-state checks of llm-homelab.

## The loop (target design, to be narrowed by the SPECs)

1. **Contract.** A `program.md` with YAML frontmatter validated by a schema before the run:
   `target_file`, `frozen` (globs the loop must not touch, always including the contract,
   tests, benches and verifiers), `gate_cmds`, `bench_cmd`, `metric` (name, JSON path,
   `direction: maximize | minimize`), `iteration_budget_s`, `job_budget_s`, `max_iterations`,
   `min_gain` and `reps`. The body states the hypothesis space in prose. The run records the
   contract's hash and stops if it changes.
2. **Proposal.** One candidate edit to `target_file` only. Proposers, in order: a fixed list of
   patches (R0, R1), then the local model (R2). The prompt is the contract, the current best
   `target_file` and the last 15 ledger rows, and must fit the model's context cap.
3. **Hard gate.** Scope check first (`git diff --name-only` is exactly `target_file`, no
   untracked files, frozen hashes unchanged), then `gate_cmds`. Any failure is `REVERT`
   with the reason; past `iteration_budget_s` the process group is killed and the row is
   `TIMEOUT`.
4. **Metric.** A paired measurement in the same job: the current best and the candidate,
   alternating, `reps` times each. `KEEP` only when the paired gain clears `min_gain`, which
   comes from an A/A calibration of that metric and scenario (R1), never from a fixed 0.5%.
5. **Decision.** `KEEP` commits the edit in the run's worktree and makes it the new best;
   anything else resets to the best. Every iteration appends one ledger row: time, hypothesis
   in one line, verdict (`KEEP`, `REVERT`, `CRASH`, `TIMEOUT`, `SCOPE`), reason, metric of
   both sides with spread, durations.
6. **Output.** The runner holds no token: the job prints the ledger and the kept commits as
   a patch series; a cloud session commits them to `autoresearch/<slug>-<date>` and opens a
   **draft** PR with the ledger as an artifact. A gain counts only after a fresh confirmation
   run against `main` (winner's curse), per the target repo's rules.

## Done when

- [ ] The contract schema exists and a bad contract fails closed before any edit. (S01)
- [ ] The supervisor runs in the cloud on a fixture target with a fixed candidate list and
      gives the expected verdict for each: a real gain `KEEP`, a neutral edit `REVERT`, an
      edit to a frozen file `SCOPE`, a hang `TIMEOUT` within budget + 10 s, a gate failure
      `REVERT`; same verdicts on 3 runs in a row; ledger rows complete. (S01)
- [ ] llm-homelab calibration done: noise floor, real iteration time and the replay check
      (LH-I003-S01, S02).
- [ ] After the AH-I008 entry gate and the answer to Q2: one bounded run with the local model
      as proposer produced a ledger with at least 10 iterations, zero `SCOPE` rows kept and
      zero kept edits that fail the confirmation run. (S02, LH-I003-S03)
- [ ] For agent-harness targets: an eval set the target file cannot game exists first. (S03)

## Gates

| Gate | Command or job | Where | Limit |
|---|---|---|---|
| Contract | schema check of `program.md` | cloud | fails closed |
| Supervisor fixture | the S01 fixture suite | cloud | expected verdicts, 3 of 3 runs |
| Repo | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS on the final tree |
| Mac runs | LH-I003's job on `llmh-gpu` | mac | see LH-I003 |

## Constraints

- Approval stays human (`intents/README.md`); no run approves, merges or edits the ratchet.
- The loop only ever writes `target_file` in a disposable worktree; the runner gets no token.
- Mac work only through the runners, one GPU job at a time, M2b first (llm-homelab
  `docs/INTENT.md`); a run is a bounded job, never a standing session.
- No paid cloud model inside the loop (owner's NG2); frontier models only write the contract
  or review the branch afterwards.
- Public repos: no secrets, addresses, machine names, ports or home paths in contracts,
  ledgers, artifacts or logs.
- Repo text in English.

## Non-goals

- Changes spanning more than one file: dropped by the loop and left for a human-led SPEC
  (owner's NG4).
- Editing tests, benches, verifiers, the contract or the ratchet (owner's NG1).
- Running on battery or next to another GPU process (owner's NG3).
- Replacing the SPEC flow: a run explores, a person decides what lands.

## Assumptions

- The tokenless output pattern of the `agent-harness (Mac)` job works for patch series of a
  few commits.
- A Rust core for the decision is allowed to read numbers produced by Python benches (the
  core stays Sans-IO; the CLI does the IO).

## Decisions taken by default

The owner asked on 2026-12-22 to go with Claude's recommendations except for real blockers and
architecture decisions. These are those recommendations; the owner can change any of them here.

| # | Topic | Decision |
|---|---|---|
| D1 | One INTENT or two | Two: this one for the shared supervisor and agent-harness targets, LH-I003 for the llm-homelab targets, Mac job and promotion, because each repo's executor reads only its own `intents/` |
| D2 | Gain threshold | `min_gain` per metric from the A/A calibration (LH-I003-S01); until measured, 2% and a paired win on every rep pair |
| D3 | Ledger | `results.tsv` is a job artifact plus the draft PR's artifact, not committed (llm-homelab rule 6) |
| D4 | First proposer | a fixed list of patches, so the supervisor is proven before any model is involved |
| D5 | Thermal | no pause on thermal state for now; alternation of the two sides absorbs drift, and each rep records the GPU clock with `bench/tools/gpufreq.py` and `pmset -g therm` (LH-I003-S01), so drift is visible in the ledger |
| D6 | `hkit verify` on llm-homelab | not part of the gate; the supervisor's scope check replaces it |
| D7 | `hkit dream eval` | not used as is; S03 defines a real eval set before any skill target |

## Open questions

Architecture only; everything else is a default above. All three answered by the owner on
2026-12-22 (chat:cmsg_01UxSukBWj4nVfUtqr2oC2zETBxKxRyn8hxXKNTScMdx2c, answering the four
recommendations in the order AH-I011 Q1, Q2, Q3, LH-I003 Q1).

| # | Question | Blocking | Recommendation | Answer |
|---|---|---|---|---|
| Q1 | Where does the supervisor live: the decision core in `hkit-core` (Rust, Sans-IO) with a thin `hkit autoresearch` command and the Mac glue in `scripts/mac_runner_job.ts`, or a standalone Bun runner shared by both repos? | yes, for S01 | Rust core plus the existing TS glue: gate policy stays in Rust (`AGENTS.md`), and the dogfood job already has the glue | Yes, as recommended ("1. Sim") |
| Q2 | The proposer and the bench need the same GPU. AH-I008 bars the local model from GPU-gated work. Allow one exception for this loop, alternating inside one job under one lock (proposer `serve` up, edit, `serve` down, gates and bench, repeat), never two servers at once? | yes, for R2 | Yes, as a named exception in AH-I008, only after its entry gate | Yes, as recommended ("2. Sim"). Written in AH-I008 as exception E1 (#90, 2026-12-23) |
| Q3 | Scheduling: one bounded job (at most 60 min, at most N iterations) dispatched only when no other Mac job is queued and no M2b job is pending, or a longer overnight job? | yes, for LH-I003-S02 | Bounded job, at most one a night, so engine CI and M2b benches never wait behind it | Yes, as recommended ("3. Sim") |

## SPECs

| SPEC | Title | State | Depends on |
|---|---|---|---|
| [AH-I011-S01](S01-supervisor.spec.md) | Contract schema, supervisor, scope and frozen-file check, per-iteration kill, ledger; fixture suite in the cloud | approved | — |
| [AH-I011-S02](S02-proposer.spec.md) | Model proposer: loopback endpoint, prompt within the context cap, full-file proposals, `NOPROPOSAL` rows, serve hooks; tested in the cloud against a scripted server (the first real local-model run is LH-I003-S03, after the AH-I008 entry gate, under E1) | approved | S01 |
| AH-I011-S03 | Eval set and frozen scorer for one skill or prompt file, then a cloud run of the loop on it | sketch | S01, AH-I008 entry gate |
| [AH-I011-S04](S04-sandbox-network-secrets.spec.md) | Sandbox: loopback-only network, no reads of keys and credentials, cleaned environment, `--require-isolation`; prerequisite of LH-I003-S03 (from the merge review of #129) | approved | S01 |
