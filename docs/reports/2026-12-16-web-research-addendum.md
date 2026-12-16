---
type: Report
title: "Web Research Addendum: JEV Review, Intent-First Design, Elixir Tooling, Hot Reload, UX Evidence and OKF"
date: 2026-12-16
status: reference
rag_index: false
tags: [research, jev, review, intent, spec-driven, elixir, hot-reload, feedback, ux, screenshots, video, okf, documentation]
related:
  - docs/adr/ADR-H11-ci-cd-auto-merge-risk-and-learning.md
  - docs/adr/ADR-H12-intent-first-design-gate-and-judge.md
  - docs/specs/SPEC-H64-ci-cd-auto-merge-and-setup.md
  - docs/specs/SPEC-H65-risk-review-specialized-agents-and-docs.md
  - docs/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
  - docs/reports/2026-12-16-elixir-agent-stages-and-docs-boundary.md
  - docs/reports/2026-12-16-observability-and-metrics-research.md
  - docs/reports/2026-12-16-lauren-tan-reference.md
---

# Web Research Addendum (2026-12-16)

Sources found on the web for the design round: JEV-as-a-Judge, intent-first/spec-driven
workflows, Elixir agent tooling, hot reload/watch fast feedback, UX screenshot/video
evidence and OKF v0.3 documentation. This is a survey; decisions are in the linked
ADR/specs.

## 1. JEV-as-a-Judge: good first pass, not sole gate

- [JEV-as-a-Judge: Accept When Confident, Escalate When Unsure](https://arxiv.org/html/2609.26550v6)
  (arXiv 2609.26550, 2026-09-29): JEV comes within ~3 points of GPT-6 where a verdict
  can be read off the text, at ~0.36% of the fee and ~0.15 s median latency; it falls
  behind where the verdict must be derived (math, code, logic). Confidence marks this
  boundary (AUROC of confidence for correctness 0.73–0.88 across tasks). With a frozen
  threshold, accepting confident verdicts and escalating the rest was 0.9 points more
  accurate than GPT-6 on 1,610 held-out pairs at 41% of its fee. Confidence routing
  weakens on style-adversarial pairs and reference-free prose; validate thresholds
  locally.
- [To Jev or Not to Jev](https://arxiv.org/html/2611.00505) (2026-10-31): System-1
  decision models are better calibrated than several generative judges (ECE 0.019–0.031
  vs 0.038–0.087); reference-guided System-1 judges are close to strong reasoning models
  on several benchmarks at much lower cost. Robustness to grader-directed text varies
  by model (0.0–4.7% Choice verdict flips under an appended note).
- [Braintrust: When Jev holds up as a judge](https://www.braintrust.dev/evals/jev-vs-gpt-eval-judges)
  (2026-09-21): use JEV as a lower-cost first pass for lower-risk or less complex
  correctness checks, then route uncertain cases to a stronger model or human. Largest
  gaps were code/math/edge cases (LiveCodeBench subset 75.7% vs 95.7% for a reasoning
  model).
- [MLflow](https://mlflow.org/blog/jev-llm-judge) (2026-09-22): 30/30 human agreement,
  369 ms median, $0.0247 per 1,000 judgments vs higher cost/latency for generative
  judges; small sample, not proof.
- [LangChain: Can Jev Be a Better Agent Evaluator?](https://www.langchain.com/blog/jev-agent-evals-langsmith)
  (2026-09-20): 500 repeated binary decisions matched the human oracle; lower variance
  makes accurate judgments more dependable in production.
- [SREGym: Jev-as-a-Judge for SRE](https://www.sregym.com/blog/jev-as-a-judge)
  (2026-11-08): ~91% agreement with LLM judge at 1/510 cost; escalating unsure cases
  raises agreement to 98.7% at a quarter of the LLM-only cost.

Implication: use JEV for cheap calibrated triage/review (risk class, scope fit, claim
groundedness, anti-slop, review depth, docs/design completeness) with confidence
threshold and escalation; System-2 and humans remain final for complex code, high/critical
risk and low-confidence cases. Calibrate and freeze thresholds before blocking.

## 2. Intent-first and spec-driven workflows

- [Spec-Driven Development as Prescribed and as Practiced](https://arxiv.org/html/2608.25202v5)
  (arXiv 2608.25202): analysis of 21 practitioners and 470,795 spec files; specs capture
  intent (often also implementation details), are used selectively, and report more
  reliable agent behavior plus greater planning/review cost.
- [Microsoft: Spec-Driven Development](https://developer.microsoft.com/blog/spec-driven-development-ai-native-engineering)
  and [GitHub Spec Kit](https://github.blog/ai-and-ml/generative-ai/spec-driven-development-with-ai-get-started-with-a-new-open-source-toolkit/):
  specify (what/why/acceptance) -> plan/design -> tasks -> implement, with review
  checkpoints; do not move to the next phase until the current one is validated.
- [Kiro spec workflow](https://aws.amazon.com/blogs/industries/from-spec-to-production-a-three-week-drug-discovery-agent-using-kiro)
  (2026-02-18): `requirements.md`, `design.md`, `tasks.md`, reviewed in order before
  implementation.
- [CircleCI: Intent-driven development](https://circleci.com/blog/intent-driven-development)
  (2026-10-02): idea -> intent -> context -> specification/plan -> implementation ->
  validation -> refinement; humans lead intent, agents gather context/implement.
- [Asana: Spec-driven development](https://asana.com/inside-asana/spec-driven-development):
  the workflow played back its understanding and raised questions before implementation;
  state stored in the repo; deterministic scripts for bookkeeping and checks.
- [VS Code: Plan work with agents](https://code.visualstudio.com/docs/agents/run/planning.md):
  answer clarifying questions, agree on the plan and verification steps, wait for
  approval before edits.

Implication: ADR-H12's `intent_contract -> design/FR/NFR/stack/milestones/draft tasks ->
JUDGE PASS -> materialize tasks` matches current SDD practice; add explicit human review
checkpoints, repo-stored state and deterministic bookkeeping.

## 3. Elixir agent tooling

- [Elixir v1.20 released](https://elixir-lang.org/blog/2026/06/03/elixir-v1-20-0-released)
  (2026-06-03; v1.20.5 changelog): gradual type inference, verified bugs, dead-code
  warnings, no annotations required; compatible with OTP 27+ including OTP 29.
- [heise: Elixir's 1.20 type system in test](https://www.heise.de/en/background/In-Test-Elixir-s-1-20-New-Intelligent-Type-System-11346174.html)
  (2026-06-26): `mix compile --warnings-as-errors` is the cheapest feedback in the agent
  loop; verified bugs have very low false positives; Dialyzer still covers whole-codebase
  success typing but projects without it have little reason to start now.
- [ElixirLS MCP](https://github.com/elixir-lsp/elixir-ls): built-in MCP server with
  find_definition, get_environment, get_docs, dependency analysis, find_implementations
  and get_type_info.
- [Tidewave Phoenix](https://github.com/tidewave-ai/tidewave_phoenix): development MCP
  with `project_eval`, live logs, SQL, source locations and docs pinned to `mix.lock`;
  scoped to `:dev`/localhost in practice.
- [Automater: Claude Code Elixir setup](https://automater.ai/intel/claude-code-elixir-phoenix-tidewave)
  (2026-11-05): connect to running app, house rules, verification loop after every edit
  (`mix format`, `mix compile --warnings-as-errors`, `mix test` via hook).
- [Martin Wišo: Elixir setup for AI development](https://www.wiso.cz/post/elixir-project-tooling-for-ai-development)
  (2026-09-10): Tidewave as dev-only dependency, tests/Mix tasks in the workflow, CI
  checks MCP handshake.
- [Reflaxe.Elixir testing infrastructure](https://github.com/fullofcaffeine/reflaxe.elixir/blob/main/docs/03-compiler-development/TESTING_INFRASTRUCTURE.md):
  feedback horizons: smallest test owning the behavior -> smallest runtime check ->
  broader affected checks -> clean full/release evidence.

## 4. Hot reload, watch mode and fast feedback

### Tools and limits

- **Elixir:** dev code reloading and `phoenix_live_reload`; [hot code reload guide](https://blog.appsignal.com/2021/07/27/a-guide-to-hot-code-reloading-in-elixir.html)
  explains module/application/release upgrades and `code_change/3` state migration;
  `:code.load_file` can return `{:error, :not_purged}`. A running process retains old
  state/layout until migrated; hot upgrade is not the same as restarting clean.
- **Rust:** [hot-lib-reloader](https://github.com/rksm/hot-lib-reloader-rs) reloads
  functions from a dylib (function body changes; signature/struct-layout/generic changes
  unsupported or unsafe); [Dioxus Subsecond](https://docs.rs/subsecond/latest/subsecond)
  hot-patches functions (~0.9 s in a 2026 comparison) but is experimental and state-type
  changes require restart; [Leptos/cargo-leptos](https://github.com/leptos-rs/cargo-leptos)
  watch mode with CSS/view hot reload and SSR limits; [Smudge](https://smudge.qaidvoid.dev/guide/hot-reload)
  refuses patches when state types change.
- **Agent-safe watching:** [rewatch](https://github.com/holovskyi/rewatch) waits for
  Enter or a trigger file before restarting so multi-file agent edits do not trigger
  dozens of broken builds; [watchexec vs bacon](https://clis.dev/compare/watchexec-vs-bacon)
  notes that for agents neither replaces running `cargo check`/`cargo test` directly
  (watchexec has JSON events; bacon is a human TUI).

### Failure modes

- [The Hot-Reload Loop Your Coding Agent Polluted](https://tianpan.co/blog/2026/06/01/the-hot-reload-loop-your-coding-agent-polluted)
  (2026-06-01): watchers calibrated for human save/think pacing misfire on agents that
  write faster than the debounce; intermediate broken states look like real errors and
  feed back into the agent's reasoning (self-exciting oscillator). Use explicit trigger
  points/debounce after the agent finishes edits, not a continuous reload stream.
- [Looping Is Not Reliability](https://arxiv.org/html/2607.24604) (arXiv 2607.24604,
  2026-08-20): stale traces harm repair (34/135 correct starts harmed vs 4/135 with
  current traces); bind evidence to the current state, not stale output.
- [Spotify Honk: strong feedback loops](https://engineering.atspotify.com/2025/12/feedback-loops-background-coding-agents-part-3)
  (2025-12-09): independent verifiers triggered automatically by component contents;
  run relevant verifiers before opening a PR; deterministic verifiers plus optional LLM
  judge.
- [Datadog: harness-first agents](https://www.datadoghq.com/blog/ai/harness-first-agents/)
  (2026-03-09): checks that answer in seconds where possible; production telemetry closes
  the loop; humans stay where properties cannot be verified automatically.
- [Martin Fowler: harness engineering](https://martinfowler.com/articles/exploring-gen-ai/harness-engineering.html)
  (2026-04-02): guides (feedforward) + sensors (feedback); feedback optimized for LLM
  consumption (actionable diagnostics).
- [Anthropic: effective harnesses for long-running agents](https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents)
  (2025-11-26): agents tend to declare done without end-to-end verification; browser
  automation/screenshots improved real bug finding.
- [Codecentric: bottleneck in the AI coding loop](https://www.codecentric.de/en/knowledge-hub/blog/the-bottleneck-in-the-ai-coding-loop)
  (2026-07-16): the slowest required sensor is the bottleneck; a fast check that verifies
  nothing is more dangerous than a slow meaningful one because it fakes trust.

Implication: build a tiered inner loop (compile/type/lint -> focused tests -> runtime/UX
evidence -> full verify). Use watch/reload with explicit agent triggers and fresh runs;
hot reload is a development aid, never acceptance evidence. Final verification runs on a
clean process/tree and records a receipt.

## 5. UX evidence: screenshots, video, traces

- [Playwright visual comparisons](https://playwright.dev/docs/test-snapshots) and
  [trace viewer](https://playwright.dev/docs/trace-viewer): `toHaveScreenshot()`
  baselines; retain trace/screenshot/video on failure and step through actions.
- [Paqad: verify the real interface](https://paqad.ai/articles/make-ai-coding-workflow-verify-the-actual-interface/)
  (2026-12-02): sizes (narrowest, phone/desktop, larger text), pointer + keyboard,
  outcome assertions, named-state screenshots, accessibility snapshot, Playwright trace
  and reviewer note.
- [Factory: visual regression with coding agents](https://factory.com/articles/coding-agent-visual-regression-testing)
  (2026-09-24): deterministic state (seed data, fixed locale/timezone, wait fonts,
  disable animations), focused snapshots, review baselines, do not regenerate every
  snapshot after a failure.
- [17th Street Labs: browser recordings](https://17thstreetlabs.com/blog/agents-that-see-the-ui)
  (2026-09-14): recordings catch flashes, jumps, repeated loading and intermediate wrong
  states that final screenshots miss; turn findings into repeatable checks.
- [ScreenshotNeo: visual testing with agents](https://screenshotneo.com/blog/visual-testing-ai-coding-agents)
  (2026-10-04): combine visual inspection, screenshot assertions and behavior-specific
  tests; a pixel diff alone does not prove an interface is correct.
- [Chrome DevTools for agents](https://developer.chrome.com/blog/p2er-ui-verification-with-devtools-for-agents)
  (2026-06-22): empirical verification mandate (logs, browser/DevTools inspection),
  screenshot comparisons against design, accessibility tree checks.

Implication: SPEC-H66 §3.1 requires screenshots of named states/viewports, video for
transitions/motion, Playwright trace on failure, visual baselines under version control,
accessibility/behavior assertions separate from pixels, and a reviewer note for critical
UX.

## 6. OKF v0.3 and documentation boundary

- [Google Cloud: Introducing OKF v0.3](https://cloud.google.com/blog/products/data-analytics/introducing-okf-v0-3)
  (2026-11-19): YAML 1.2 frontmatter, CommonMark/GFM, RFC 3339; `.md` without `type`
  (README/AGENTS/CONTRIBUTING/SKILL) is skipped by OKF consumers; only current
  verifications count (verification invalidated when content changes later); bundles
  tolerate missing optional fields/broken links but validators warn.
- [OKF SPEC v0.3](https://github.com/open-knowledge-format/open-knowledge-format/blob/main/SPEC.md)
  and [annotated guide](https://okf.md/spec): minimal Markdown+YAML, type values not
  centrally registered, relative links; provenance/sources and footnotes.
- [Diátaxis](https://diataxis.fr/start-here): tutorials, how-to, reference, explanation
  as four distinct documentation kinds.

Implication: docs role checks can use OKF-compatible frontmatter/provenance/verification
freshness without forcing all repo docs into a bundle; README/AGENTS/SKILL remain valid
inside or outside bundles; Tucupi remains the separate knowledge compiler.

## 7. Where this changed our docs

- ADR-H11/SPEC-H64: mise/bun CI, risk-tiered review, auto-merge policy, post-merge loop,
  setup.
- ADR-H12/SPEC-H61/62/65: intent-first gate, design agent, JUDGE before tasks.
- SPEC-H65: JEV as first-pass reviewer (not sole gate), specialized Elixir agents,
  docs role vs Tucupi.
- SPEC-H66: AC contract, verification recipes, JUDGE verification, Definition of Done,
  UX screenshot/video/trace evidence, fast inner loop vs hot reload.
