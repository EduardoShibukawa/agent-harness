---
type: Governance
id: GOV-004
title: Agent Harness — Skills, Hooks, Evaluator Contracts, and Conventions (the executable environment)
description: The operational scaffolding the agent runs on (not part of the submitted product): executable skills in harness/scripts/ (product-facing CLIs stay in scripts/), TypeScript Orca & lifecycle hooks in harness/hooks/ installed explicitly via make harness-install (zero .sh git hooks, no silent install), structured ledger/evaluator contracts in harness/governance/, and conventions-as-code, all enforced by harness/tests/test_harness_contract.py.
tags: [governance, harness, skills, hooks, orca-hooks, typescript, mise, conventions, agent-environment, sdlc]
related:
  - harness/governance/GOV-003-sdlc-trust-loop.md
  - harness/governance/GOV-002-implementation-roadmap.md
  - docs/specs/SPEC-005-security-and-collector-ui.md
  - docs/atrs/ATR-004-chaos-load-and-ops-gates.md
  - docs/adr/ADR-006-delivery-k8s-argo-and-trace-verified-sdlc.md
  - docs/adr/ADR-007-parse-once-routing-and-cost-criterion.md
  - docs/specs/SPEC-006-containers-k8s-argo-and-preprod-verifier.md
  - docs/atrs/ATR-005-delivery-k8s-and-trace-gates.md
updated: 2026-11-20T12:00:00-03:00
---

# GOV-004 — Agent Harness: Skills, Hooks, Evaluator Contracts, and Conventions

> The "environment" is where trust is built (Lauren Tan). This document specifies the executable harness
> that runs the [GOV-003](GOV-003-sdlc-trust-loop.md) loop. Its single rule: **every piece is executable and
> verified by `harness/tests/test_harness_contract.py`.** A skill is an executable script (in
> `harness/scripts/` for delivery tooling, `scripts/` for product-facing CLIs) plus an agent-discoverable
> skill descriptor; **a hook is written in TypeScript inside a dedicated `harness/hooks/` folder, using
> Orca's native Hook Plugin API (`orca/worker`) and TypeScript lifecycle runners, installed explicitly via
> `make harness-install` (never ad-hoc `.githooks/*.sh` shell scripts, never silently on `make sync`/`make run`)**;
> a prompt is a structured ledger or evaluator contract; a convention is an active lint/type/AST check.

---

## 1. Current state (live harness)

| Harness component | Today | Verified by |
|---|---|---|
| Skills | 8 executable CLIs: delivery tooling in `harness/scripts/` (`verify`, `statechart`, `reflect`, `orchestrate`), product-facing CLIs in `scripts/` (`reconcile`, `route-audit`, `verify-preprod`, `release`), each paired with a canonical stub in `harness/skills/` generated into `.claude/skills/` + `.opencode/skills/` by `make harness-install` | `harness/tests/test_harness_contract.py`, `harness/tests/test_orchestrate.py`, `tests/test_release.py` |
| Hooks | TypeScript `harness/hooks/` package: Orca native hook plugin `local.alti-harness` + lifecycle runners (`agent-hook.ts`, `pre-commit.ts`, `pre-push.ts`, `pre-merge.ts`, `install.ts`), installed explicitly via `make harness-install` (zero `.sh` git hooks, no silent install) | `orca plugin validate harness/hooks` / `orca plugin test harness/hooks`, `harness/tests/test_harness_contract.py` |
| Prompts / Contracts | `harness/governance/feedback_ledger.jsonl` (append-only, `reflect.py check --strict`), the Independent Evaluator Contract, the Wave Orchestration Plan Contract, and the Release Promotion & Rollback Contract | `harness/scripts/reflect.py check --strict`, `harness/tests/test_harness_contract.py` |
| Conventions | ruff + pyright + `ruff format` + AST import/trace/container/manifest rules + deterministic hotspot gate (`N >= 3`) | `make lint`, `make typecheck`, `make fmt`, `tests/contract/test_import_boundaries.py`, `harness/tests/test_harness_contract.py` |

---

## 2. Principle — executable and self-tested, not prose

- **A skill is an executable CLI (supporting `--help` and deterministic exit codes) with a canonical stub in
  `harness/skills/<skill>/SKILL.md`, generated into `.opencode/skills/<skill>/SKILL.md` and
  `.claude/skills/<skill>/SKILL.md` by `make harness-install` (the generated copies are gitignored; the
  canonical source is committed).** Never store skills in `docs/skills/`, where no agent runtime discovers
  them automatically.
- **Hooks live in a dedicated `harness/hooks/` directory, are written 100% in TypeScript (`.ts`, zero `.sh`
  scripts), target Orca & agent lifecycle events first (not just `git commit`), and are installed
  explicitly (D3: no silent install).**
  - Git hooks fire too late in an agent loop (only at `git commit`/`push`) and `.sh` scripts become fragile
    quoting spaghetti.
  - Because our primary runtime is **Orca**, `harness/hooks/` combines:
    1. **Orca Native Hook Plugin (`harness/hooks/orca-plugin.json`, `harness/hooks/src/worker.ts`,
       `harness/hooks/src/worker.test.ts`):** uses Orca's `trusted-worker` TypeScript hook API
       (`import type { OrcaWorkerApi } from 'orca/worker'`, validated with
       `orca plugin validate harness/hooks` and tested with `orca plugin test harness/hooks`) to intercept
       `terminal.send`, `agent.tool.before`, `agent.prompt.before`, `editor.save.before`, and
       `workspace.create.after` in real time (`< 2 s` deadline, no build step — Orca transpiles TypeScript
       directly).
    2. **TypeScript Lifecycle Runners (`harness/hooks/pre-commit.ts`, `harness/hooks/pre-push.ts`,
       `harness/hooks/agent-hook.ts`, `harness/hooks/install.ts`):** executed natively by Node
       (`node --experimental-strip-types`) via `mise run hooks:*`, providing structured JSON stdin/stdout
       for agent hooks (Claude/OpenCode/Antigravity) and fast gate execution.
    3. **Installed explicitly via `make harness-install` (D3):** `mise.toml` pins `node` alongside `python`
       and `uv` in `[tools]` and declares the gate-runner tasks (`hooks:pre-commit`, `hooks:pre-push`,
       `hooks:pre-merge`, `hooks:agent`), but **nothing auto-installs on `mise` `enter`/`postinstall` and
       `make sync`/`make run` never touch `.git/hooks`**. `make harness-install` writes the TypeScript git
       shims (resolving the hooks dir via `git rev-parse --git-path hooks`, so linked worktrees and
       `core.hooksPath` work), generates `.claude/settings.json` + `.claude/skills/` + `.opencode/skills/`
       from the canonical `harness/` sources, prints what changed, and is idempotent;
       `make harness-uninstall` removes exactly what install created (never `.claude/settings.local.json`
       or other user files).
- **No unsolicited Markdown from prompts.** Instead of asking agents to fill prose templates in the repo,
  `write`/`promote` records a validated JSON line in `harness/governance/feedback_ledger.jsonl`, and `review` is
  the system prompt contract for the independent evaluator subagent.
- **Self-verifying harness (`harness/tests/test_harness_contract.py`, run by `make test-tooling`):** parses
  this specification and fails `pytest` if any declared skill script, TypeScript hook in `harness/hooks/`,
  `mise.toml` task entry, generated agent config, or enforced convention is missing or broken.

---

## 3. The four components (for this repo)

### 3.1 Skills (executable capabilities)

| Skill | Entrypoint | Runs | Replaces |
|---|---|---|---|
| `verify` | `harness/scripts/verify.py` | **Two speeds:** (1) `--fast` runs the Node DOM harness (`tests/ui/test_ui_js.py` with interactive `DOM_SHIM` supporting `click`/`input`/`disabled`/`requestSubmit`) in `< 2 s`; (2) `--browser` (with `--feature`, `--base-url`, `--screenshot-dir`, `--audit-only`, `--json-out`) drives Orca's embedded browser (`harness/scripts/ui_smoke.py`), captures the 4 viewports `1440x900`, `1280x800`, `390x844`, `375x812`, and **on failure automatically dumps the pre-close diagnostic pack**: accessibility `snapshot` + labeled `screenshot` + browser `console` + last 30 lines of `.server.log` | source-grep tests (`test_review_ui.py`, `test_g3_10_*`); the manual `WORKSPACE-SMOKE.md` SEND-bypass checklist |
| `reconcile` | `scripts/reconcile_raw.py` | static raw-to-Gold SQL reconciliation + dynamic `assert_system_invariants` + the 200-customer property sweep (`tests/property/test_all_customers_invariants.py`) | static-only, single-customer (`cus_iufrdrca`) checks |
| `statechart` | `harness/scripts/statechart.py` | imports the live state tables from `src/copilot/store/approvals.py`, `altpay/model_time.py`, and `src/copilot/routing/table.py` (`Frame` + `DECISION_TABLE`); verifies graph invariants (every non-terminal reaches a terminal; `consumed`/`rejected` have out-degree 0; `act == question` has zero edges to `mode == draft`) and emits the live statechart | reviewing intent by re-reading source code or hand-drawn diagrams |
| `reflect` | `harness/scripts/reflect.py` | subcommands: `mine` (extracts historical findings from Orca/OpenCode sessions), `record` (appends a promoted finding + `enforced_by` test/rule to `harness/governance/feedback_ledger.jsonl`), `check` (enforces the deterministic hotspot gate **N ≥ 3** and verifies every `enforced_by` target exists), and `dream` (aggregates the full corpus by `(module, root_cause_class)` to flag architectural hotspots) | acting only on the last review comment; a separate `promote` script |
| `route-audit` | `scripts/route_audit.py` | given a message or EN/PT paraphrase pair, prints the parse-once `Frame(act, referent, topic, mode, confidence, slots)`, the matched `D01`–`D16` decision-table row, and any semantic collision/ambiguity | guessing which order-dependent regex in the legacy routing cascade matched |
| `verify-preprod` | `scripts/verify_preprod.py` | against a live split-mode preprod (`--base-url`, `--jaeger-url`): `/health` split-mode parity, optional `--toolbox-probe-url` isolation, UI CSP, the Brindlecove Gold read, the prompt-injection block and HITL `draft -> reject`; then reads the same turns back from Jaeger `/api/traces` (matched by the `quellbrook.request_id` tag) and asserts `ATR-T01` (one `traceID` across `quellbrook-chat` and `quellbrook-toolbox`), `ATR-T02` (`quellbrook.model_cost_cents == 0`, zero `llm` spans), `ATR-T03` (`quellbrook.guardrail_reason == "prompt_injection"`, zero toolbox writes) and `ATR-T04` (zero secret canaries, bearer credentials or `error=true`). Every check is `{id, name, passed, detail}`; `--json-out` writes the evidence report and `--record-failure` appends a `reflect.py`-format finding. Tested offline by `tests/test_verify_preprod.py` | eyeballing the Jaeger UI after a deploy; trusting in-process span tests alone for a real network hop |
| `orchestrate` | `harness/scripts/orchestrate.py` | Validates disjoint-ownership wave plans (`validate-plan`), checks worker diffs against `owns` (`check-diff`), computes quota-aware routing (`check-quotas` over `orca account list --json`) and renders worker/validator briefs (`render-brief`) | ad-hoc multi-agent launches without ownership or cross-model review gates |
| `release` | `scripts/release.py` | Promotes immutable verified tags/digests `preprod -> prod` gated on `verify_preprod.py` + Jaeger traces (`ATR-T01..T04`) and `harness/scripts/reflect.py check --strict`; performs deterministic `rollback` with automatic `feedback_ledger.jsonl` recording and tracks revert-rate (`<= 0.5%`) | mutable `:0.1.0` tag overwrites during dev push and manual/untracked prod syncs |

### 3.2 Hooks (Orca Native TypeScript Hooks + Lifecycle Runners in `harness/hooks/`, installed via `make harness-install`)

All hooks live in **`harness/hooks/`** (written in **TypeScript**, zero `.sh` scripts) and are installed
explicitly via **`make harness-install`** (`mise.toml` pins the tools and declares the gate-runner
`hooks:*` tasks; there is no mise `[hooks]` auto-install, and `make sync`/`make run` never touch
`.git/hooks`):

| Hook / Layer | Entrypoint (TypeScript) | Trigger / Installation | What it enforces | Budget |
|---|---|---|---|---|
| **Orca Native Hook Plugin** | `harness/hooks/orca-plugin.json`, `harness/hooks/src/worker.ts`, `harness/hooks/src/worker.test.ts` | Orca `trusted-worker` plugin `local.alti-harness` (`orca.hooks.on(...)`), validated by `orca plugin validate harness/hooks` and tested by `orca plugin test harness/hooks` via `mise run hooks:orca-test` | Intercepts `terminal.send` and `agent.tool.before` in real time: denies writes/deletes to `data/` (`ATR-D01`), denies `--no-verify` / trigger bypasses, and blocks edits to hotspot modules when `reflect.py check` reports `N >= 3` unrefactored point-fixes | `< 200 ms` |
| **Agent Turn / Tool Hook** | `harness/hooks/agent-hook.ts` | Invoked on agent lifecycle events (`PreToolUse` / `PostToolUse` / `Stop` via `mise run hooks:agent` or the generated `.claude/settings.json`), reading JSON from `stdin` and emitting structured JSON decisions | `PreToolUse` denies `data/` mutations and gate bypasses and **exits `2`** with `{"decision":"deny"}` on stdout (never silently allows); `PostToolUse` is **path-routed** — Python edits run the AST import-boundary contract, UI edits the CSS/no-CDN contract, `Dockerfile`/compose edits the container contract, `deploy/` edits the deploy-manifest contract; `Stop` runs `reflect.py check --strict`; a timed-out step **fails closed** (`exit 2`, `{"decision":"deny"}` with a `(timed out after <ms>ms)` reason), never a silent pass; git bypass patterns are matched per unquoted shell segment, so quoted separators can neither hide nor invent a bypass | `< 200 ms PreToolUse / < 15 s PostToolUse` |
| **Pre-Commit Gate** | `harness/hooks/pre-commit.ts` | Installed as a git shim by `make harness-install` (`mise run hooks:pre-commit` runs it directly) | Runs `ruff format --check` + `ruff check` + `pytest -q tests/contract/test_import_boundaries.py harness/tests/test_harness_contract.py` + `python harness/scripts/reflect.py check --strict` | `< 1 s` |
| **Pre-Push Gate** | `harness/hooks/pre-push.ts` | Installed as a git shim by `make harness-install` (`mise run hooks:pre-push` runs it directly) | Runs `make typecheck` (`pyright`) + `make test` + `make test-tooling` (harness contracts) + `python harness/scripts/verify.py --fast` (Node DOM behavioral tests) + `orca plugin test harness/hooks` + the **offline PR #22 delivery/tracing contracts** (`tests/test_container_contracts.py`, `tests/test_deploy_manifests.py`, `tests/test_tracing.py`, `tests/integration/test_etl_stages.py`) | seconds |
| **Pre-Merge Gate** | `harness/hooks/pre-merge.ts` (`mise run hooks:pre-merge` / `make pre-merge`) | Autonomous merge gate; opt-in `--with-preprod` for the live preprod gate | `make test-all` + `make test-evals` + `make test-tooling` + 200-customer invariants + `hypothesis.stateful` state machines + EN/PT metamorphic parity + `python harness/scripts/verify.py --browser`; **with `--with-preprod`** it then runs `python scripts/verify_preprod.py` (live split-mode deployment + Jaeger trace gates `ATR-T01..T04`, evidence in `.storage/preprod/verify-preprod.json`) and passes `--record-failure` so a red gate appends a ledger finding. The default run never needs Docker, Kubernetes or Jaeger | minutes (+ ~10 s with `--with-preprod`) |

`pre-commit` and `pre-push` stay offline and fast (`ATR-T05`): the preprod verifier runs only through the
`verify-preprod` skill, `make verify-preprod`, `harness/hooks/pre-merge.ts --with-preprod`, or the Argo Workflows
Preprod Verification DAG (`SPEC-006 §5`).

### 3.3 Structured Contracts (replacing prose prompt templates)

To prevent agents from generating unsolicited Markdown files, only four prompt/contract artifacts exist:

1. **The Write/Promote Ledger Contract (`harness/governance/feedback_ledger.jsonl`):**
   Every bug fix or review resolution appends one JSON object verified by `harness/scripts/reflect.py check`:
   `{"id": "ARCH-39", "session": "...", "module": "src/copilot/routing/concepts.py", "root_cause_class": "lexical_routing_collision", "fix_type": "regex_patch" | "property_test" | "lint_rule" | "arch_refactor", "enforced_by": "tests/test_..."}`
   - **Cross-module recurrence** (same `root_cause_class` in ≥ 2 modules) → must be promoted to `lint_rule` or a type boundary (`TenantScope`).
   - **Same-module recurrence** (`N >= 3` `point_fix`/`regex_patch` in the same `(module, root_cause_class)` without a subsequent `arch_refactor` or `lint_rule`) → `harness/scripts/reflect.py check` fails the build in `pre-commit`.
2. **The Independent Evaluator Prompt Contract (`harness/skills/review/SKILL.md`):**
   The exact system prompt used when spawning an independent review subagent or Orca evaluation wave. It
   mandates running `make pre-merge`, inspecting `harness/scripts/statechart.py` and `harness/scripts/verify.py` outputs,
   and **forbids** approving or rejecting based on source-text `grep`.
3. **Wave Orchestration Plan Contract (`harness/scripts/orchestrate.py`):**
   A Wave Plan JSON schema (`name`, `base_ref`, `waves[].workers[]`) enforcing **disjoint `owns`** between
   parallel workers, a **`data/` prohibition** in every `owns`/`forbids` (`ATR-D01`), a **mandatory oracle**
   command list per worker, and **cross-model validator separation** (the validator must be a different
   agent/model family from every implementer unless `cross_model` is documented). `check-diff` audits the
   real git diff against `owns`; `check-quotas` routes on measured usage from `orca account list --json`
   and blocks an entire bucket group when any window is at/above the threshold. Tested by
   `harness/tests/test_orchestrate.py`.
4. **Release Promotion & Rollback Contract (`scripts/release.py`):**
   **Immutable tag/digest pinning** (mutable `dev`/`latest` and empty tags are rejected; the preprod-verified
   images are promoted without rebuild), a **fresh `verify_preprod.py` gate** (`ATR-T01..T04` evidence in
   `.storage/preprod/verify-preprod.json`, age-bounded and every check passed), an append-only
   `.storage/releases/release-history.jsonl`, and an **automatic `feedback_ledger.jsonl` entry on rollback**
   validated by `reflect.py` before it is written. Tested by `tests/test_release.py`.

### 3.4 Conventions (as code)

| Convention | Encoded as | Enforced by |
|---|---|---|
| `altpay` ↔ `src` ↔ `common` boundaries | AST import rule + ruff | `tests/contract/test_import_boundaries.py` + `make lint` |
| `data/` read-only outside `etl/` + `reconcile_raw.py` | AST / ruff check | `tests/integration/test_medallion.py` + `harness/tests/test_harness_contract.py` |
| money-as-cents | `Cents` NewType + pyright | `make typecheck` |
| tenant scope | `TenantScope(CanonicalCustomerId)` NewType at HTTP boundary | `make typecheck` + `tests/property/test_all_customers_invariants.py` |
| deterministic intent routing | parse-once `Frame` (`src/copilot/routing/`) + explicit decision table `D01`–`D16` (no handler text re-reads or regex cascade) | `scripts/route_audit.py` + `tests/contract/test_routing_parse_once.py` + `tests/unit/test_routing_parity.py` |
| container hygiene | one multi-stage `Dockerfile` (`etl` / `toolbox` / `chat` targets), pinned base digests, numeric `USER 1000:1000`, allowlist `.dockerignore` (no `data/`) | `tests/test_container_contracts.py` + `make docker-lint` (`hadolint`, `ATR-K01`/`K02`) |
| manifest hygiene | Kustomize base + `preprod`/`prod` overlays: `runAsNonRoot`, `readOnlyRootFilesystem`, `replicas: 1` + `Recreate`, `ENABLE_TEST_HOOKS=0`, toolbox `NetworkPolicy`, zero committed secrets | `tests/test_deploy_manifests.py` (offline `kubectl kustomize` render, Argo CD image overrides, Argo Workflows CLI/volume contracts, `ATR-K04`) + `scripts/k8s_bootstrap.py` (pinned k3s/chart versions, secrets only on stdin) |
| trace hygiene | span attributes only through `common/tracing.py::safe_attributes` (no secret keys/values, no headers); turn facts as `quellbrook.*` tags; `llm.call` spans only when a model runs | `tests/test_tracing.py` (in-process) + `scripts/verify_preprod.py` (live Jaeger, `ATR-T01..T04`) |
| wave isolation & quota routing | `validate-plan` / `check-diff` / `check-quotas` | `harness/scripts/orchestrate.py` + `harness/tests/test_orchestrate.py` |
| immutable release promotion & rollback | `promote` / `rollback` gated on `verify_preprod.py` | `scripts/release.py` + `tests/test_release.py` |
| OTel module isolation | AST rule: `opentelemetry` imported only in `common/tracing.py` | `tests/contract/test_import_boundaries.py` |

---

## 4. How the harness materializes GOV-003

| GOV-003 principle | Harness piece |
|---|---|
| promote-to-check | `harness/scripts/reflect.py record` + `harness/scripts/reflect.py check` enforced by `harness/hooks/src/worker.ts` (Orca hook), `harness/hooks/agent-hook.ts`, and `harness/hooks/pre-commit.ts` |
| feedback ledger + "dream" (look at the whole corpus, including past Orca sessions) | `harness/scripts/reflect.py mine` / `dream` over `harness/governance/feedback_ledger.jsonl` |
| verify with developer tools, not grep | `harness/scripts/verify.py` (`--fast` Node DOM + `--browser` Orca Browser with auto-diagnostic dump) |
| "nuance → slop" (legacy regex router) | `reflect check` catching lexical routing collisions (`N >= 3`) → parse-once `Frame` + `D01`–`D16` decision table (GOV-003 §6.4, ADR-007) + `scripts/route_audit.py` |
| static analysis & real-time guardrails | TypeScript hooks in `harness/hooks/` (Orca plugin `harness/hooks/src/worker.ts` + `harness/hooks/pre-commit.ts` + `harness/hooks/pre-push.ts`) installed explicitly via `make harness-install` |

---

## 5. Unified 4-Step Execution Sequence (aligned with GOV-003 §7)

1. **Step 1 — Session Mining + TypeScript Orca Hooks in `harness/hooks/` (explicit
   `make harness-install`) + `reflect` (< 1 s brake):**
   Mine all historical Orca/OpenCode `alti` sessions into `harness/governance/feedback_ledger.jsonl`; build
   `harness/scripts/reflect.py` (`mine`, `check`, `record`, `dream`); configure `ruff` + `pyright`; create the
   TypeScript `harness/hooks/` package (Orca native hook plugin `harness/hooks/orca-plugin.json` +
   `harness/hooks/src/worker.ts` + `harness/hooks/src/worker.test.ts`, plus `harness/hooks/pre-commit.ts`,
   `harness/hooks/pre-push.ts`, `harness/hooks/agent-hook.ts`, `harness/hooks/install.ts`) installed by the
   explicit `make harness-install` (zero `.githooks/*.sh`, never silently on `make sync`/`make run`); add
   `harness/tests/test_harness_contract.py`.
2. **Step 2 — Expanded `reconcile` (uncover the 9.x → 8 cause):**
   Add `assert_system_invariants`, `tests/property/test_all_customers_invariants.py` (all 200 customers in
   `gold/customer_360.parquet`), and `tests/property/test_state_machines.py` (`hypothesis.stateful` over `state.db`
   and `copilot.db`).
3. **Step 3 — Resolve Hotspot #1 (Parse-Once `Frame` Router + `route-audit`, ADR-007):**
   Replace the legacy regex cascade with `src/copilot/routing/` (`understand()` → immutable `Frame` with `act`,
   `referent`, learned pure-Python topic, token-level slots, and `collisions` → `D01`–`D16` decision table) +
   `scripts/route_audit.py` + EN/PT metamorphic parity and parse-once AST tests, and record `arch_refactor` in
   `feedback_ledger.jsonl`.
4. **Step 4 — Two-speed `verify` + `statechart` (kill the grep tests):**
   Extend the Node `DOM_SHIM` in `tests/ui/test_ui_js.py` to replace source-greps in `test_review_ui.py` /
   `test_review_copilot.py` and automate the `WORKSPACE-SMOKE.md` SEND bypass; promote `harness/scripts/ui_smoke.py`
   into `harness/scripts/verify.py` with automatic failure diagnostics; add `harness/scripts/statechart.py`.
