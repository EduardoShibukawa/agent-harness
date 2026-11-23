---
name: orchestrate
description: Official Wave Orchestration protocol using disjoint file ownership, quota-aware routing (opencode deepseek-free + cross-model validator), and harness/scripts/orchestrate.py.
---
# Official Wave Orchestration Protocol

Use this skill for every supervised multi-worker wave on `alti`. The protocol is deterministic and
gate-driven: ownership is declared up front, quotas decide the router, and every implementation
wave is independently validated by a different model family before integration.

## 1. Wave DAG (never skip a stage, never poll)

```
Plan -> check-quotas -> validate-plan -> worktree create -> parallel worker-start
     -> end turn (no polling) -> check-diff -> Cross-Model Independent Validator
     -> Integrator -> Preprod/Traces -> #release
```

1. **Plan** — write the Wave Plan JSON: `name`, `base_ref`, and `waves[]` with `id`, `parallel`,
   and `workers[]` (`id`, `role`, `agent`, `model`, `owns`, `forbids`, `oracle`). Roles are
   `implementer`, `integrator`, `validator`, `merger`.
2. **check-quotas** — run `orca account list --json` and pipe it into
   `python harness/scripts/orchestrate.py check-quotas --input -` (or `--live`). Decide the router from
   measured usage, never from habit.
3. **validate-plan** — `python harness/scripts/orchestrate.py validate-plan <plan.json>` must exit `0`
   before any worktree exists. It enforces disjoint ownership, `data/` in every `forbids`, non-empty
   `oracle`, unique worker ids, and a cross-model validator.
4. **worktree create** — for each worker `orca worktree create <id>` first. This is mandatory for
   OpenCode: `orca worktree create` MUST run BEFORE
   `orca orchestration worker-start --worktree <id> --agent opencode --model cent-ai/deepseek-v4.1-flash-free`.
5. **parallel worker-start** — start all workers of a wave together, each bound to its own worktree
   and brief (`render-brief`).
6. **end turn (no polling)** — after dispatching, stop. Do not sleep, poll, or `check` in a loop.
   Orca wakes the coordinator when a worker settles (`worker_done`, escalation, or failure).
7. **check-diff** — for every returning worker run
   `python harness/scripts/orchestrate.py check-diff --plan <plan.json> --worker <id>` against the real
   git diff (plus untracked/staged files). The git-derived path diffs from `git merge-base <base_ref> HEAD`,
   not the base branch tip, so commits that landed on the base while the worker was in flight are not
   misattributed to the worker. A boundary violation rejects the wave.
   If a worker stopped on a transient error before committing, recover in place with
   `python harness/scripts/retry_worker.py <dispatch> <task> <worktree> [--model ...]`: it stops the failed
   dispatch, snapshots the worktree's uncommitted state, starts a fresh opencode `--retry-of` worker on the
   same task/worktree, and sends a "Resume partial work" note carrying that snapshot.
8. **Cross-Model Independent Validator** — a fresh session of a different model family reviews the
   merged wave (see §4) before integration.
9. **Integrator** — a dedicated integrator wave resolves shared files and cross-phase contracts.
10. **Preprod/Traces** — run the preprod / distributed trace gates (`verify-preprod`, `ATR-T01..T04`).
11. **#release** — merge only after every gate is green and the coordinator reports the release.

## 2. Disjoint File Ownership (`owns`)

- Every worker declares the only paths it may change in `owns`; parallel workers **in the same wave
  must have zero overlap** (exact paths, directory prefixes such as `src/copilot/` vs
  `src/copilot/agent.py`, and globs such as `harness/hooks/*.ts` vs `harness/hooks/pre-*.ts` all count).
- A worker may create, edit, or delete **only** files under its `owns`. Anything else is a
  `check-diff` violation and must be reverted, never silently accepted.
- `data/` is **always forbidden** (`ATR-D01`, raw exports are read-only). Derived artifacts live in
  `.storage/`. Never own `data/`, `.git/`, `.env`, or `.storage/`.
- Shared files (`Makefile`, `mise.toml`, `docs/`, `harness/governance/feedback_ledger.jsonl`) are
  never handed to parallel workers: they belong to a **dedicated integrator wave** that runs alone,
  after the implementation waves are validated.

## 3. Quota-Aware Routing

- Always measure first: `orca account list --json`, then
  `python harness/scripts/orchestrate.py check-quotas --live` (or save the snapshot and pass `--input`).
- **Implementation, mechanical/well-scoped work, and `verify-and-merge`** go to `opencode` with
  `--model cent-ai/deepseek-v4.1-flash-free` (`$0`). Remember the OpenCode invariants:
  - `orca worktree create` MUST run **before**
    `orca orchestration worker-start --worktree <id> --agent opencode --model cent-ai/deepseek-v4.1-flash-free`.
  - `--effort` is unsupported on this path — omit it.
  - `opencode2` does **not** accept launch-time `--model`; it runs from its own config file.
- **Architecture, security, ambiguous design, and cross-model validation** go to a **different model
  family** (`antigravity` Gemini, `claude`, or `codex`) whose quota is below the threshold.
- Block/flag any provider or bucket at `usedPercent >= 90` (default threshold) or with
  `status != "ok"`. When `claude` is 100% and `antigravity` `Claude and GPT models` is 100% while
  `antigravity` `Gemini Models` is below threshold, route validation to `antigravity` (Gemini) and
  never to `claude` or `Claude and GPT models`.
- Never route a validator to the same `agent`+`model` family as the implementers.

## 4. Independent Cross-Model Validator

- Every implementation wave MUST be reviewed by a **fresh session of a different model family**
  bound by `harness/skills/review/SKILL.md` (generated into `.claude/skills/` and `.opencode/skills/` by
  `make harness-install`).
- The validator is **zero source-grep**: it approves or rejects only on behavioral evidence —
  real exit codes, DOM events, HTTP responses, SQLite ledger triggers, statechart outputs, and
  invariant tests. Source-text `grep` is not evidence.
- The validator explicitly checks for **`cross_phase_contract_mismatch`**: an earlier phase's
  contract (schema, API shape, CSS tokens, ledger columns, routing `Frame`) must still match the
  later phase that consumes it.
- `validate-plan` fails if an `implementer` has no `validator`, if the validator reuses an
  implementer's `id`, or if it shares the implementers' model family — unless `cross_model` is
  explicitly documented.

## 5. Worker Obligations

- If `.venv/bin/python` does not exist, run `make sync` first.
- Work only inside `owns`; keep `data/` byte-identical (`ATR-D01`) and never hardcode secrets.
- Run the worker's full `oracle` command list and capture exact exit codes.
- Commit cleanly on the worktree branch with a Conventional Commit message.
  **NEVER** use `--no-verify` (or `git commit -n`) — hooks and pre-merge gates must run.
- Call `worker_done` exactly once, with the oracle outputs and commit SHA:
  `orca orchestration send --from <session> --type worker_done --subject "<status>" --body "<done; found; left>" --task-id <task> --dispatch-id <dispatch> --outcome succeeded`.
  If blocked, escalate instead of pretending success.
