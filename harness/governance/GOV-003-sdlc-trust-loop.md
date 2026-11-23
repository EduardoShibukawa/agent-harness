---
type: Governance
id: GOV-003
title: Autonomous SDLC — Trust Pyramid, Verification Ladder, Feedback Ledger, and the Inner/Outer Loop
description: How the Poteto trust pyramid and the low-trust/high-trust loop map onto the Quellbrook bounded contexts, and the plan to (a) replace self-referential string/grep verification with real runtime + property + formal verification, (b) replace the regex router with a root-cause architecture fix, and (c) run an autonomous SDLC that self-heals by aggregating the whole feedback corpus instead of the last comment.
tags: [governance, sdlc, trust-loop, verification, runtime-verification, property-based-testing, feedback-ledger, self-healing, autonomous]
related:
  - harness/governance/GOV-001-grill-me-decisions.md
  - harness/governance/GOV-002-implementation-roadmap.md
  - docs/adr/ADR-002-oltp-ledger-and-ddia-transactions.md
  - docs/adr/ADR-003-hybrid-rag-and-llm-budget-optimization.md
  - docs/atrs/ATR-001-medallion-data-gates.md
  - docs/atrs/ATR-004-chaos-load-and-ops-gates.md
  - docs/adr/ADR-006-delivery-k8s-argo-and-trace-verified-sdlc.md
  - docs/adr/ADR-007-parse-once-routing-and-cost-criterion.md
  - docs/specs/SPEC-006-containers-k8s-argo-and-preprod-verifier.md
  - docs/atrs/ATR-005-delivery-k8s-and-trace-gates.md
updated: 2026-11-20T01:30:00-03:00
---

# GOV-003 — Autonomous SDLC: Trust Pyramid, Verification Ladder, Feedback Ledger, and the Inner/Outer Loop

> Source: *"All Code Is Slop (Except Mine)"* — Lauren Tan (Grok Bot, SpaceXSI), ai.engineer 2025.
> The meta-job of the engineer is to **invest in the agents' environment** so quality rises as velocity
> rises — not to review faster. Trust is built by making the wrong thing hard to express (codebase) or
> impossible to pass (static analysis + verification), and by letting the agent verify its own work
> against **behavioral evidence produced with developer tools**, not by a human (or a script) re-reading
> source text.

---

## 1. The problem (diagnosis, refined)

Our loop is the **low-trust loop** ("most people get stuck here"): agent writes → human reviews → issues
found → agent fixes *only that one* → repeat. Nothing is learned between cycles, so review cost scales
with change count instead of shrinking. The talk's fix is the **promote-to-check** edge: every correction
becomes a deterministic check or an API change.

Two observations make the failure concrete in this repo:

1. **The review is self-referential, so a dropped grade (9.x → 8) is invisible to it.** Our verification
   asserts what we already believe: exact figures (`"3,779.06"`), exact phrases, and docs-that-match-code.
   It passes while an external grader observes a dimension we never encoded.

2. **The review itself has accumulated "slop" in the talk's exact sense.** `routing_lexicon.py` (since round 11b `src/copilot/routing/concepts.py`, ADR-007)
   declares **~59 regex signals** (in `SIGNALS`) plus **~50 hardcoded phrase tokens** (`APPROVE_PHRASES`,
   `REJECT_PHRASES`, `_SMALL_TALK`) and 9 mechanism families — **every one annotated with the review round
   that added it** (`ARCH-25`, `ARCH-39`, `ARCH-41`, `SYN-01`, `CORRECTNESS-01`, `UX-07`, `D8`…). Each
   round produced one more regex or one more collision rule ("longer phrases first", "a hedge is never an
   approval"). This is the talk's *timer workaround became a pattern*: a per-feedback patch justified by a
   comment, copied until it is a ~60-regex fortress duplicated across EN and PT. It is this project's
   `useEffect` — nuance that demands judgment, and so produces slop.

The root cause of both is the same: **we act on the last feedback instead of the whole corpus.** The signal
is only visible in aggregate — "every round added a regex to fix routing" means the *lexical router* is the
problem, not the next missing phrase.

---

## 2. The trust pyramid mapped onto Quellbrook

```mermaid
flowchart TD
    subgraph T1["① CODEBASE — base boa (widest / cheapest / most leverage)"]
        direction LR
        C1["Bounded contexts: altpay · src · common<br/>import boundaries (test_import_boundaries)"]
        C2["CQRS: read-only Gold tools vs append-only ledgers"]
        C3["DDIA: BEFORE UPDATE/DELETE triggers RAISE(ABORT)"]
        C4["⚠️ tenant isolation relies on discipline:<br/>customer_id: str is loose everywhere"]
        C5["⚠️ the regex router (routing_lexicon.py):<br/>the 'useEffect' that became slop"]
    end

    subgraph T2["② STATIC ANALYSIS — ⚠️ the gap (2nd widest / cheap)"]
        direction LR
        S1["Lint (ruff): import boundaries, no raw token,<br/>no hardcoded secret, TenantScope/NewType"]
        S2["Types (pyright/mypy) over altpay + src"]
        S3["Format (ruff format) deterministic"]
        S4["Rule: a recurring review comment becomes<br/>a lint rule / property test / API change"]
    end

    subgraph T3["③ VERIFICATION — runtime + property + formal"]
        direction LR
        V1["Runtime: a developer CLI drives the real app<br/>(DOM/a11y tree/console/state) — not grep"]
        V2["Property: hypothesis.stateful over the real<br/>SQLite WAL (state machines + invariants)"]
        V3["Independent oracle: reconcile_raw.py generalized<br/>to dynamic mutation (clock/payments/holds)"]
        V4["Formal: state-machine model checked against<br/>the running code, not a detached .tla"]
    end

    subgraph T4["④ PROSE — rules / skills / docs"]
        direction LR
        P1["CLAUDE.md + OKF as spec + RAG source,<br/>not a review crutch"]
        P2["Ban unsolicited .md justifications and<br/>prose-snapshot tests (test_g6_26)"]
    end

    subgraph T5["⑤ HUMAN REVIEW — tip (most expensive)"]
        direction LR
        H1["Only: intent (statechart / turn_plan)<br/>+ HITL 'Approve action'"]
    end

    T1 --> T2 --> T3 --> T4 --> T5
```

| Layer (talk) | Quellbrook artifact | Status |
|---|---|---|
| Codebase / API | bounded contexts, CQRS, append-only ledgers, gold-only reads | ✅ strong — our biggest asset |
| Codebase / API (risks) | `Cents`/`TenantScope` are enforced at the HTTP boundary only (interior code still accepts loose `int`/`str`), so the type wall is partial | ⚠️ honest debt — boundary-only typing, not a full internal newtype wall |
| Static analysis | `make lint` (ruff + AST import boundaries + `reflect.py check`), `make typecheck` (pyright over `src`, `altpay`, `common`), `make fmt` (`ruff format`) | ✅ active — wired before `pytest`; `make fmt` still checks a curated file set rather than the whole tree (selective scope debt) |
| Harness | TypeScript hooks in `harness/hooks/` (Orca plugin `local.alti-harness`, `agent-hook.ts`, `pre-commit.ts`, `pre-push.ts`, `pre-merge.ts`) installed explicitly via `make harness-install` | ✅ active — real-time deny (exit `2`), path-routed `PostToolUse`, `Stop` ledger check |
| Delivery / OTel | PR #22 offline contracts (`test_container_contracts.py`, `test_deploy_manifests.py`, `test_tracing.py`, `test_etl_stages.py`) + `scripts/verify_preprod.py` (`ATR-T01..T04`) | ✅ active — trace-verified preprod gate is opt-in and red blocks merge |
| Verification (runtime) | ATR gates, golden dataset, `reconcile_raw.py`, `harness/scripts/verify.py --fast`/`--browser` (4 viewports + diagnostic pack) | ✅ active and inside the agent's loop |
| Verification (property/formal) | `tests/property/test_state_machines.py` (`hypothesis.stateful`) + `tests/property/test_all_customers_invariants.py` | ✅ active for HITL, budget, clock and tenant invariants |
| Prose | CLAUDE.md + OKF | ✅ strong; some invariants still prose-only |
| Human review | review + HITL | 🔴 the bottleneck we are shrinking |

The widest layers — **codebase** and **static analysis** — are the "base boa". We have the codebase layer
but it carries two architecture-level risks (loose tenant IDs, the regex router). Static analysis is the
cheapest high-leverage investment we have not made; it converts most `CLAUDE.md` invariants from *memory*
into *enforcement*.

---

## 3. The verification ladder (how to "verify for real")

The talk's review "shrunk into looking at verification artifacts" (videos, screenshots, statecharts). Its
ranked evidence, from weakest to strongest — with our suite's current position marked:

```mermaid
flowchart TD
    Ln1["-1 · SOURCE GREP<br/>assert 'disabled: budgetBlocked' in card<br/>(tests the source text, not behavior) — test_review_ui.py"]
    L0["0 · STRING / SNAPSHOT<br/>assert '3,779.06' in answer / startswith('**No reply…')<br/>(self-referential) — ATR exact values, test_review_*.py"]
    L1["1 · EXACT-VALUE vs INDEPENDENT ORACLE<br/>recompute from data/*.csv with plain SQL (reconcile_raw.py)"]
    L2["2 · PROPERTY / INVARIANT<br/>balance drops by exactly the paid amount; budget ≥ 0;<br/>tenant isolation for all customers"]
    L3["3 · RUNTIME BEHAVIORAL (developer tools)<br/>drive the real app: DOM / a11y tree / console / state<br/>(the agent verifies like a developer)"]
    L3V["3V · VISUAL & RESPONSIVE BEHAVIORAL EVAL<br/>4 viewports (1440x900, 1280x800, 390x844, 375x812)<br/>+ 6-dimension cross-model rubric — harness/scripts/verify.py --browser"]
    L3T["3T · DEPLOYED RUNTIME + DISTRIBUTED TRACE<br/>drive the real split-mode preprod (chat → toolbox pods),<br/>then assert the Jaeger trace of that exact turn — verify_preprod.py"]
    L4["4 · FORMAL MODEL<br/>state-machine check that invariants hold across ALL states<br/>(hypothesis.stateful against the real SQLite)"]
    Ln1 --> L0 --> L1 --> L2 --> L3 --> L3V --> L3T --> L4
```

- **Rung −1 is the grep test the owner calls out as nonsense.** It asserts on `src/copilot/ui/js/*.js`
  source text, so it can pass while the rendered button is broken. The fix is rung 3.
- **Rung 0–1 is why a dropped grade is invisible**: it mirrors our own expectation. Rung 1
  (`reconcile_raw.py`) is correct and must be *generalized* to dynamic mutation, not just static ETL.
- **Rung 3 is the "real test with tools the LLM can debug" principle.** `harness/scripts/verify.py --fast` runs the
  Node DOM harness; `harness/scripts/verify.py --browser` drives Orca's embedded browser
  (`orca tab/goto/wait/snapshot/fill/click/check/eval/viewport/console`) with a labeled screenshot per viewport.
- **Rung 3V is rung 3 for visual quality.** A UI change is captured at **four viewports** — `1440x900`,
  `1280x800`, `390x844`, `375x812` — and scored by the independent (cross-model) validator against the
  **6-dimension rubric** in `harness/skills/review/SKILL.md`: *Visual Hierarchy & ARQ-003 Fidelity*,
  *Layout & 4-Viewport Alignment*, *Contrast & A11y*, *State Completeness*, *Domain Trust & Zero IDs*,
  *CSP/Budget/Trace Integrity*. A layout that only works at desktop width fails rung 3V even when rung 3 passes.
- **Rung 3T is rung 3 on the deployed system, with the trace as the verification artifact** (`ADR-006`,
  `SPEC-006 §5`). In-process tests (`tests/test_tracing.py`) prove the instrumentation; only a real
  deployment proves the hop: separate pods, the real network, the real exporter. `scripts/verify_preprod.py`
  drives the preprod chat service with unique `X-Request-Id`s, then reads those exact turns back from
  Jaeger's `/api/traces` and asserts behavior from the spans: one `traceID` across `quellbrook-chat` and
  `quellbrook-toolbox` (`ATR-T01`), `quellbrook.model_cost_cents == 0` and no `llm` spans on a Gold read
  (`ATR-T02`), `quellbrook.guardrail_reason == "prompt_injection"` and zero toolbox writes on an injection
  (`ATR-T03`), and zero secrets or `error=true` in any span (`ATR-T04`). The trace is evidence a reviewer can
  open; a "PASS" line alone is not.
- **Rung 4 must run against the real code** (`hypothesis.stateful.RuleBasedStateMachine` over `state.db`
  and `copilot.db`), not a detached TLA+ file that drifts from the SQL.

---

## 4. The loop we are building (with the feedback ledger)

```mermaid
flowchart LR
    P["🗺️ 1 · PLAN<br/>OKF spec + Wave Plan JSON<br/>(harness/scripts/orchestrate.py validate-plan)"] --> O["🧭 2 · ORCHESTRATE WAVES<br/>disjoint owns · quota-aware routing<br/>parallel workers + briefs"]
    O --> I["✍️ 3 · INNER LOOP<br/>deterministic checks<br/>(ruff · pyright · fmt · pytest · ATR)"]
    I -->|"fails"| I
    I -->|"passes"| R["🔍 4 · CROSS-MODEL REVIEW<br/>independent validator: zero grep,<br/>behavioral evidence + check-diff"]
    R -->|"changes requested"| I
    R -->|"approve"| V["🚦 5 · PREPROD + TRACES + VISUAL EVAL<br/>verify_preprod.py (ATR-T01..T04)<br/>verify.py --browser (4 viewports, 6 dims)"]
    V -->|"fails"| I
    V -->|"green"| REL["🚀 6 · #release<br/>promote immutable tag/digest<br/>preprod -> prod · deterministic rollback"]
    REL --> F["💭 7 · REFLECT / DREAM<br/>feedback ledger · trend detection<br/>promote-to-check"]

    F -.->|"append finding"| FL[("📒 feedback ledger<br/>(append-only)")]
    FL -.->|"recurring root-cause class →<br/>refactor the base"| P
    REL -.->|"rollback records a finding"| FL
```

The seven stages are the **official SDLC**: *Plan → Orchestrate Waves → Inner Loop → Cross-Model Review →
Preprod + Traces + Visual Eval → `#release` → Reflect/Dream*. A stage never starts before the previous stage
is green, and every failure loops back to the inner loop (stage 3) rather than to a manual hot-fix.

Two mechanisms make the loop *converge* instead of repeat:

1. **Promote-to-check** (the dotted `P` edge): a recurring review comment becomes a lint rule, a property
   test, or an API change — so that class never needs review again.
2. **The feedback ledger + reflection pass** (the `📒` / `💭` edges): every finding is appended to an
   append-only ledger with `{round, artifact, finding, root_cause_class, resolution}`. A periodic offline
   pass (the "dream") aggregates the whole corpus — **not the last comment** — and detects *trends*. When a
   root-cause class recurs (e.g. "routing misclassification" → 60 regexes across 8 rounds), the pass proposes
   an **architecture refactor** (replace the router) instead of another patch. This is the "categorical
   elimination" from the talk, applied at the meta level so the loop *self-heals*.

   The ledger is **executable, not prose**: a validated `feedback_ledger.jsonl` with entries
   `{id, module, root_cause_class, fix_type, enforced_by}` (`fix_type ∈ {point_fix, regex_patch, property_test,
   lint_rule, arch_refactor}`). A deterministic gate (run in `make lint`/`pytest`) enforces the **hotspot rule
   N ≥ 3**: no `(module, root_cause_class)` may accumulate ≥ 3 `point_fix`/`regex_patch` entries without a
   following `arch_refactor`/`lint_rule`; the build turns red with *"Hotspot detected: <module> has 3 point-fixes
   for <class> — refactor the abstraction, do not add a 4th patch."* This is the rule that would have stopped the
   60-regex router at its third patch.

---

## 5. Plan — four stages to an autonomous SDLC

### Stage 1 — Static analysis + the feedback ledger (atomic, ~1 day)
- Add `ruff` (lint + format + import sorting) and `pyright`/`mypy`; targets `make lint`, `make typecheck`,
  `make fmt`, wired **before** `pytest`.
- Encode the prose invariants as rules: import boundaries (`altpay`↔`src`), no `data/` outside `etl/` and
  `reconcile_raw.py`, no hardcoded secrets, and a `TenantScope`/NewType so `customer_id` is no longer a bare
  `str` in tenant-scoped signatures (make cross-tenant reads *unrepresentable*).
- Stand up the **feedback ledger** (append-only) and seed it from the existing review rounds + health checks.

### Stage 2 — Stateful property testing (replaces "property" + "formal")
- Add `hypothesis`; write `tests/property/test_state_machines.py` with `RuleBasedStateMachine` over the **real**
  `AltPayEngine` and `CopilotStore`: draft → claim → approve/reject → `advance_clock` → crash-mid-execution →
  retry → duplicate `client_request_id` → reserve/settle model-time holds.
- After every transition, assert the **global invariants** (see §6): financial conservation, budget ≥ 0,
  every chat-originated write has an `approval_id` consumed exactly once, append-only triggers hold.
- Gate: `make test` includes it; a `hypothesis` failure is a red build.

### Stage 3 — Runtime behavioral verification in two speeds (kill the grep tests)
- Write a **feature map** (feature → how a user reaches it → what proves it works), reusing the OKF `docs/`
  as the shared vocabulary.
- **Fast layer (< 2 s, in every `pytest`):** extend the Node DOM harness in `tests/ui/test_ui_js.py` (its `DOM_SHIM`
  is ~15 lines) to simulate `click`/`input`/`disabled`/`form.requestSubmit()`, so the source-grep tests
  (`test_review_ui.py`, `test_review_copilot.py::test_g3_10_*`) become real component-mount + event + DOM-tree
  assertions in milliseconds — no grep, no browser.
- **Full-stack layer (~15 s, pre-merge and when UI/flows change):** promote `harness/scripts/ui_smoke.py` into a
  reusable **developer CLI** (`--feature`, `snapshot`, `screenshot`, `console`, `a11y`) driving the real Orca
  browser with `LLM_MODE=deterministic JEV_MODE=off` (LLM cost `$0.00`) + one `LLM_MODE=remote` stub scenario.
- **On failure, the CLI dumps the diagnostic pack automatically** — accessibility snapshot + browser console +
  last 30 lines of `.server.log` + screenshot — so the agent debugs like a developer instead of going blind
  after a `print("FAIL")` (today `ui_smoke.py` closes the tab on the first failed assertion).
- Automate the `WORKSPACE-SMOKE.md` manual SEND-bypass checklist in the fast layer (real `requestSubmit()` at
  2/2 touches changes nothing; `SEND` enables the button).
- Add a **statechart view** of the HITL approval flow so a human reviews *intent* by pointing at a transition.

### Stage 4 — Autonomous outer loop
- Only after Stages 1–3: every stage from here on is a **deterministic gate**, never a manual step. The
  unified sequence is *Plan → Orchestrate Waves → Inner Loop → Cross-Model Review → Preprod + Traces +
  Visual Eval → `#release` → Reflect/Dream*.
- **Official Wave Orchestration Protocol (`harness/scripts/orchestrate.py` + `harness/skills/orchestrate/SKILL.md`):** every
  multi-worker wave is declared as a Wave Plan JSON with **100% disjoint `owns`** (`validate-plan` fails on
  any overlap, any `owns` under `data/`, or a missing oracle), routed by **measured quota** from
  `orca account list --json` (`check-quotas` blocks whole bucket groups at `usedPercent >= 90`), and
  returned through `check-diff` before integration. Each implementation wave is then validated by an
  **independent cross-model validator wave** (different model family, zero source-grep), explicitly
  checking `cross_phase_contract_mismatch` across parallel worker outputs so an earlier phase's contract
  (schema, API shape, CSS tokens, ledger columns, routing `Frame`) still matches the phase that consumes it.
- **`#release` stage (`scripts/release.py` + `release/SKILL.md`):** promotion is **immutable tag/digest
  promotion `preprod -> prod` without rebuild** — the exact images preprod verified are what prod runs.
  It is gated on a fresh `scripts/verify_preprod.py` report (including the distributed Jaeger
  `ATR-T01..T04` evidence) and on `harness/scripts/reflect.py check --strict`; a deterministic `rollback` restores
  the captured previous tag/digest and appends an automatic `feedback_ledger.jsonl` entry (three rollbacks
  of the same module/class trip the N ≥ 3 hotspot brake). The stage tracks the talk's **revert rate**
  (`rollbacks / promotes`, alert above **0.5%**).
- **Preprod deployment + distributed trace verification (rung 3T, `ADR-006`):** labeling a PR `preprod`
  makes Argo CD deploy that commit's images into an ephemeral `quellbrook-pr-<N>` namespace on the local
  `k3d` cluster; the Argo Workflows Preprod Verification DAG waits for readiness, runs the staged Medallion
  ETL, then runs `scripts/verify_preprod.py` against the preview and Jaeger. Locally the same gate is
  `make verify-preprod` or `harness/hooks/pre-merge.ts --with-preprod`. A red verifier blocks the merge exactly like
  a red test, and `--record-failure` appends the finding to the feedback ledger so recurring preprod
  failures feed the N ≥ 3 hotspot rule. The inner loop (`make run`, `pre-commit`, `pre-push`) never needs
  Docker, Kubernetes or Jaeger (`ATR-T05`).
- **Visual & responsive eval (rung 3V):** `harness/scripts/verify.py --browser` captures all four viewports and the
  cross-model validator scores them against the 6-dimension rubric before `#release`.
- Human review shrinks to intent + HITL (already the product contract, GOV-001 #7).

---

## 6. Missing mechanisms (added after independent review)

For autonomy to be safe given append-only ledgers, mandatory HITL, and tenant isolation:

1. **Global financial conservation invariant** — an oracle `assert_system_invariants(engine, copilot_store,
   gold)` run after *any* action/sequence: `effective_outstanding == gold_outstanding − Σ runtime_payments`;
   `budget.spent == Σ budget_ledger + Σ active_holds ≤ 50000`; every `/chat`-originated write has exactly one
   `approval_event` with `state=consumed` and `approval_attempts.state=succeeded`.
2. **Multi-tenant verification (all 200 customers)** — not just `cus_iufrdrca`: stratified archetypes (USD vs
   CAD, 0 vs >90d overdue, with/without consent, 0/1/2 touches, homonyms, the `cus_iccaubcu` alias), asserting
   *properties* (correct cents in the right currency, no other tenant's name/invoice/balance leaks, zero raw
   tokens) instead of fixed strings. Today `test_no_raw_tokens.py` runs for a single customer.
3. **In-process vs split-HTTP parity** — `make run` (in-process) and `make docker-run` (split `:8000`↔`:8001`
   with `ALTPAY_INTERNAL_TOKEN`) must behave identically; an agent must not add an `AltPayEngine` shortcut that
   works in-process and breaks over HTTP.
4. **Routing metamorphic parity (EN/PT + paraphrases)** — the same intent, paraphrased or translated, must
   produce the same `TurnPlan(mode, read_tools, write_tools_allowed, requires_llm)`. This gate is what forces
   the router to be *semantic*, not a lexical regex cascade.

   **The replacement (parse-once, deterministic at `$0.00`, `ADR-007`):** a single immutable **`Frame`** built once in `src/copilot/routing/frame.py::understand` — combining closed step-0 gates (`step0.py`), EN+PT speech-act rules (`act ∈ {request, ask, question}` with Q7 rule-constraint tie-breakers), an orthogonal `referent` (`open_draft | other_tenant | past_activity | policy_rule | account_state | none`), a calibrated pure-Python topic scorer (`engine.py` over `model.json`, with `TOPIC_ENGINE=lexicon` fallback), token-level slots (`slots.py` + `unsupported.py`), and semantic `collisions`, backed by the bilingual concept dictionary (`src/copilot/routing/concepts.py`) — followed by one explicit 16-row **decision table** (`src/copilot/routing/table.py::DECISION_TABLE`, `D01`–`D16`). Structural invariants in `Frame.__post_init__` and `TurnPlan.__post_init__` make `act == "question"` never map to `mode == "draft"` or expose write tools; handlers never re-read the message (`tests/contract/test_routing_parse_once.py`). `Jev`/`LLM` stays optional and restrict-only. (The repo already proved this pattern: `tests/property/test_sanitize_property.py` replaced regex HTML patching with a 6000-string property test after ARCH-36/ARCH-42.)

---

## 7. Immediate actions (highest leverage first)

1. **`tests/property/test_all_customers_invariants.py`** — sweep all 200 `gold/customer_360.parquet` customers with the
   canonical questions + draft attempts, asserting financial/multi-tenant/no-raw-token **properties**. This is
   the most likely to reveal the 9.x → 8 cause in seconds.
2. **`tests/property/test_state_machines.py`** with `hypothesis.stateful` + the global-invariant oracle (§6.1), run
   against the real SQLite. Delivers verification-ladder rungs 2 and 4 in one step and makes any autonomous
   commit unable to violate HITL, idempotency, or append-only ledgers.
3. **Close static analysis (ruff + pyright) and promote `ui_smoke.py` into a developer verification CLI** that
   drives the real app and replaces the source-grep tests (§5.3).

---

## 8. Risks and traps

1. **Decorative TLA+** — a detached `.tla` model for a system whose risk lives in SQLite `BEGIN IMMEDIATE`,
   `RAISE(ABORT)` triggers, and HTTP exceptions between `state.db`/`copilot.db` is "verification theatre". Use
   `hypothesis.stateful` against the real code.
2. **Prose-snapshot tests contradict the talk** — `test_g6_26` asserts `" instead of " in b and "because" in b`
   on `README.md`; that is a snapshot over *prose*, the opposite of "comments are liabilities".
3. **`test_review_*.py` freezing UX regressions** — literal substrings (`startswith("**No reply to any of the 6
   touches…**")`) break when an agent *improves* wording; refactor to structural assertions (blocks/1, facts
   present, no internal tokens, `pending_approval` state).
4. **Ignoring the real-LLM path** — almost all local verification runs `LLM_MODE=deterministic JEV_MODE=off`;
   `src/copilot/llm_turn.py` / `model_calls.py` are far less exercised. Add fuzzing of `RemoteLLMTurn` outputs
   so post-LLM validation never degrades a response.

---

## 9. Guardrails (from the talk, applied to us)

- **"Whenever you correct your agent, lint against it or categorically eliminate the problem."** Every review
  comment ends in a check (Stage 1/2) or an API/architecture change (the reflection pass).
- **"Nuance tends to lead to slop."** The regex router is the proof. Replace nuance-requiring lexical routing
  with a semantic router (learned classifier or a formal intent grammar) so the decision is not a 60-regex
  cascade.
- **"Directory structure is a form of context."** Keep `altpay/`, `src/`, `common/` explicit; enforce with lint.
- **"Comments are liabilities."** Put guidance in lint diagnostics, not comments/prose; OKF docs stay as spec +
  RAG source.
- **"Code is memory."** Clean deprecated/anti-pattern examples in the same change that adds the rule preventing
  them.
