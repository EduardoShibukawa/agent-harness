# Flow & state audit — agent-harness monorepo (2026-12-21)

Read-only audit of the current state of every app in the monorepo: what it does, how to use it, its features and flows. Test counts are static counts from the source tree; prior green runs are recorded where noted.

## 1. Map of apps

| App | Language | Role | Entry point |
| --- | --- | --- | --- |
| `crates/hkit-core` | Rust (Sans-IO) | Deterministic policy core | library |
| `crates/hkit-cli` | Rust | `hkit` CLI + `hkit-*` dispatcher | `hkit` |
| `data-ml` | Python (`hkit-data`) | Medallion ETL, verifiers, judges, dream lab | `hkit-medallion`, `hkit-verify-*`, `hkit-judge*`, `hkit-dream` |
| `projects/orchestrator` | Elixir (`workshop`) | Agent runtime + ADLC orchestrator | `mix workshop.*` |
| `adapters` | TypeScript (bun) | Host shims (Claude, OpenCode, Pi, Antigravity, Codex) | hook configs + TS glue |
| `harness` | Python | Eval/AB/EGD probe/self-improve tooling | `harness/*.py` |
| `packs`, `skills`, `roles.json`, `schemas`, `templates` | declarative | Portability contract, skills, roles, JSON schemas | loaded by hkit/Workshop |

## 2. hkit (Rust)

**What it does:** portable deterministic safety floor and toolkit for building artisanal harnesses. Not an agent runtime.

**How to use:** `hkit doctor`, `hkit verify --diff --ratchet --layer all`, `hkit hook pre|post|stop`, `hkit intel --diff --jit`, `hkit route`, `hkit run start|end`, `hkit curate --bots`, `hkit graph`, `hkit attach`, `hkit install-user`, `hkit mise sync`, `hkit setup --layout legacy|dot-harness --app <rel>`.

**Features/flows:**
- Policy/hooks: pre/post/stop guards, Bronze read-only (`HG-BRONZE-*`), loop/write guard, secret redaction, circuit breaker, context-budget advisory.
- Verify: fail-closed diff/ratchet/layers (`contract`, stack packs, ETL/UI/API), structured findings with hints, receipts (`blake3`), tier-3 mutation opt-in.
- Intel/route: JIT context, symbol map, code intelligence, model routing/quota, curate hotspots, bots drift.
- Config: `.harness/config.yaml` + `.harness/<app>/config.yaml` merge (root floor unioned, app craft overrides), legacy `harness.yaml` fallback.

**State:** 2 crates only; 859 `#[test]` in `crates/`. Prior green: fmt, clippy `-D warnings`, `cargo test`. `hkit doctor` ok for root, `data-ml`, `projects/orchestrator`.

**Gaps:** H27 real-session spans (E10/E11) open; H35 AC-4 real A/B runs open.

## 3. data-ml (Python)

**What it does:** Medallion ETL (Bronze read-only -> Silver -> Gold) plus deterministic verifiers and eval/judge CLIs.

**How to use:** `cd data-ml && uv run hkit-medallion run|module-health|export-shards`, `uv run hkit-verify-etl|ui|api`, `uv run hkit-judge`, `uv run hkit-dream ...`, `uv run pytest -q`.

**Features/flows:**
- Bronze connectors (OpenCode, Claude, AGY, Pi, hkit receipts/history/hook_state), redaction, manifests.
- Verifiers: ETL conservation, UI/API surface, CLI verify.
- E4/E5: `judge`, `judge_cascade`, `surface`, `evidence`, `worktree_probe`, `recursion`, `library`, `calibrate`, `skills_mcp`, `evolution`, `profile_metrics`.

**State:** 343 `def test_` across `data-ml/tests` and `data-ml/src` (static count).

**Gaps:** H27 evidence, H35 AC-4. Docs-tools research pending format decision (SPEC-H65 docs role).

## 4. Workshop (Elixir)

**What it does:** our agent runtime + artisanal harness for this repo. Intent -> design -> JUDGE -> tasks -> sandboxed runner -> verify receipt -> AC verify -> risk/escalation -> PR contract.

**How to use:** from `projects/orchestrator/`:
- `mix workshop.agent --workdir PATH --prompt "..." --model ...` (also `--agent external --command pi`).
- `mix workshop.chat`, `mix workshop.goal --goal ... --verify "mix test" --max-turns N`.
- `mix workshop.orchestrate --prompt ...` and Elixir API `Workshop.Orchestrator.submit/status/inbox/inbox_task/wait_task/resume`.
- `mix workshop.demo`, `workshop.setup`, `workshop.answer`, `workshop.gate`, `workshop.docs`, `workshop.metrics`, `workshop.channel`, `workshop.eval`.
- `mix run ../../.storage/orca/adlc_dogfood.exs` (16 checks).

**Features/flows:**
- Agent: 8 tool names (`terminal`, `write_file`, `edit_file`, `read_file`, `search`, conditional `task_get`, `verify`, `fast_check`), guards (restore/checkout/reset/truncation), step limit, fallback, trace per span, `learn`.
- Orchestrator: per-task process, isolated workdirs, durable inbox per `task_id`, event-sourced SQLite state.
- Extensions registry (`Workshop.Extensions`): `:agent_prompt`, `:agent_result`, and `:tool_defs` (called by `agent/tools.ex`); `:tool_execute` and extension loading are planned.
- Intent module: `IntentContract`, `DesignPacket`, `AcContract`, `JudgeGate`, `Workflow`.
- Sandbox: OS-process code-mode, script policy, runner client/main.
- Policy: autonomy L1-L4 by risk; L4 hard off.

**State:** 381 `test "..."` in `projects/orchestrator/test`; prior `mix test` 362 passed; `mix format --check-formatted` and warnings-as-errors clean.

**Gaps:** `workshop.setup --apply` real apply not implemented; auto-merge off; H27/H35 evidence; eval with real runs (H68).

## 5. adapters (TypeScript, bun)

**What it does:** host lifecycle glue for external agents; gate policy stays in Rust.

**How to use:** installed by `hkit attach` / `hkit install-user`; configs `claude_settings.json`, `antigravity_hooks.json`, `codex_hooks.json`; TS glue `agent_shim.ts`, `opencode_plugin.ts`, `pi_extension.ts`.

**State:** tests `agent_shim.test.ts`, `opencode_plugin*.test.ts`, `pi_extension.test.ts` (run with bun).

**Gaps:** no Workshop adapter (by design; Workshop is the runtime).

## 6. harness (Python)

**What it does:** evaluation, A/B, EGD probe, self-improvement tooling.

**How to use:** `harness/eval.py`, `ab_test.py`, `egd_probe/runner_elixir.py`, `feature_ab/`, `self_improve.py`, `propose.py`, `promote.py`.

**State:** 293 `def test_` across `harness` (201 in `harness/tests`, static count).

**Gaps:** H35 AC-4 pilot runs (feature validation partial: 20 runs, SbE best; discovery validation running).

## 7. End-to-end flow today

1. Spec/task (docs/specs, docs/tasks) + `.harness` config.
2. Workshop intent -> design packet -> JUDGE gate -> tasks.
3. Workshop agent or external worker (Orca) edits code and runs checks.
4. hkit verify (contract + stack + layers) -> receipt/blake3 -> PASS/FAIL.
5. AC verifier -> risk -> escalation -> PR contract -> human merge.
6. Observability: traces/metrics, event log, post-merge learning.

## 8. Documentation coverage per app (2026-12-21)

| App | Documented? | Where | Missing |
| --- | --- | --- | --- |
| `crates/hkit-core` | Yes | `AGENTS.md`, `ARCHITECTURE.md`, specs | module docs are inside specs, no README per module |
| `crates/hkit-cli` | Yes | `README.md`, `docs/status/ESTADO-ATUAL.md` | `hkit --help` covers commands |
| `data-ml` | Partial | root `README.md`, `docs/reference/workshop/` (no) | no `data-ml/README.md` with module map; verifier CLIs documented only in specs/reports |
| `projects/orchestrator` | Yes | `projects/orchestrator/README.md`, `docs/reference/workshop/` (56 modules) | `setup --apply` and auto-merge limits stated |
| `adapters` | Partial | `AGENTS.md`, root `README.md` | no `adapters/README.md` (install steps, per-host contract) |
| `harness` | Yes | `harness/README.md`, reports | `feature_ab`, `self_improve` flows only in reports |
| declarative (`packs`, `skills`, `schemas`, `templates`) | Yes | `AGENTS.md`, `schemas/`, `docs/INDEX.md` | none |

The missing READMEs (`data-ml`, `adapters`) are planned docs work, not created here to
keep this turn planning-only. All app states above were re-read from source and docs.

## 9. Scores vs external tools (planning estimate, not executed)

Scores are a 0–10 judgment from reading code and docs, the way the owner asked for an
audit even without running the tools. Comparisons are known tools, not benchmarks.

| App / flow | Score | Compared with | Why / decision |
| --- | --- | --- | --- |
| hkit policy + verify floor | 8 | ESLint/Ruff, Semgrep, pre-commit, Nx/Turborepo boundaries | Rich fail-closed gate with receipts and hints. Keep. |
| hkit judge/verify CLIs + badges | 6 | promptfoo, LangSmith/Langfuse evals | Works, but behavior baseline per artifact is missing. Add baseline. |
| data-ml Medallion | 8 | dbt, OpenLineage | Read-only Bronze + redaction + conservation checks are strong. Keep. |
| data-ml judges + verifiers (ETL/UI/API/CLI) | 7 | promptfoo, Playwright visual, DeepEval | Good pieces; no single scenario runner per artifact type. Unify in VERIFIER. |
| Workshop agent runtime | 7 | pi, OpenCode, Claude Code, Antigravity | Clean tools/trace/guards; prompt hardcoded, no AGENTS/skills loader, subagents missing. Fix first. |
| Workshop orchestrator + ADLC | 8 | Orca workers, Agent SDK loops, llm-homelab autopilot | Isolated tasks, durable inbox, escalation, policy L1-L4. Need factory loop + no monitoring. |
| Workshop extensions | 5 | pi extensions, OpenCode plugins | Registry exists (`:tool_defs` called by tools.ex); `:tool_execute` and extension loading missing. Core change. |
| adapters (TS) | 7 | host-native hook bridges | Thin and correct; limited by host hooks. Keep as shims. |
| harness (eval/AB/EGD) | 7 | SWE-bench harness, promptfoo | Real A/B; H35 AC-4 and baseline per artifact still open. |
| Process INTENT/SPEC/JUDGE/AC | 7 | Tessl/Spec Kit spec-driven flows, ADLC talks | Intent/JUDGE gate exists; TASKS cheap-model routing + VERIFIER/BASELINE need the SPEC. |

## 10. Current usage vs factory vision

- Usage (agentsview 30d, 388 sessions): multi-agent real, cache hit 98.6%, Bash ~60%,
  plan mode 0%, subagents 0.175/session, compactions ~0.5/session. The owner still
  watches sessions -> factory requires async escalation and no monitoring.
- hkit use is strong in `agent-harness` (churn 0.525) and low-churn in `llm-homelab`
  (0.059). The gap is behavior baseline + JUDGE for cohesion, not more gates.
- Workshop runs its own ADLC dogfood but has not yet run the full
  INTENT->SPEC->TASKS->JUDGE->VERIFIER+baseline loop on a real artifact.

## 11. Key gaps to the target vision

- Workshop extension events: `:tool_defs` exists; `:tool_execute` and extension loading are incomplete; extension-first tooling not complete.
- Workshop does not yet load AGENTS.md/skills/rules/commands (system prompt hardcoded in `agent.ex`).
- Declarative subagents (for our Elixir agent) not implemented.
- H27/H35 evidence open; `setup --apply` real; auto-merge off.
