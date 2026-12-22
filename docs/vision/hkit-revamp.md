# hkit — Revamped Vision (Artisanal Harness Toolkit)

## Purpose

`hkit` is a portable harness and toolkit to **create** artisanal harnesses. It is not
a finished harness for one repo. It gives any repo or agent the deterministic floor,
portable craft guidance, and the tools to compose its own harness (conventions, rules,
skills, AGENTS.md, docs, hooks, profiles) on top.

All work here is done by LLM agents with dogfood. The owner builds this to improve
their own use and learn; every practice must prove itself through dogfood and
measurement.

## What hkit is

- Portable across providers: opencode, pi, codex, claude, our Elixir agent, others.
- A fixed safety floor: hooks (pre/post/stop), `verify` (diff, ratchet, layers),
  blake3 receipts, circuit breaker, Bronze read-only, secret/PII redaction, context
  budget, quota, model routing.
- Portable craft: per-stack architecture, design patterns and best-practice guidance,
  plus templates, skills, rules, AGENTS.md and docs that guide the agent and help it
  use the repo well. Deterministic where possible; guidance where not.
- Model capability catalog and cost/speed profiles (`budget` / `normal` / `fast`).
- A deterministic core in Rust (Sans-IO) plus a thin CLI. No daemon. Fail-closed.
- Evidence-driven: a feature enters only after measured pain. Self-improvement runs
  `--once`, never as a daemon.
- Future inputs (evidence-first): reference-aware code retrieval (code graph from
  LSP/SCIP where available, tree-sitter fallback), session-learned repo facts/tool
  pruning/loop guard (spannercg, TokenEconomizer), and doc-grounded knowledge packs
  from real docs with provenance and preferences (open-items 8–9). Measure savings
  first; no feature without measured value.

## What hkit is not

- Not an agent runtime: no model loop, no model calls, no tool dispatch.
- Not coupled to any single agent or language. It does not know Elixir, and Elixir
  does not know it.
- Not a frozen harness. It does not hardcode one repo's craft; it ships portable
  per-stack guidance and composes repo-specific files for each repo.

## Observability

- Observability applies to `hkit` too: every command (verify, intel, judge, contract,
  hooks) emits spans/events and receipts with a trace ID, redaction before any write,
  and local OTLP JSON. No daemon is needed.
- Metrics for hkit's context: verify pass/fail and duration, gate reasons, tokens and
  context saved, tool calls, cache hits, receipt age/staleness, defect escapes,
  baseline result/drop.
- Shared contract with Workshop is data only: W3C `traceparent`, local OTLP JSON,
  versioned JSON schemas for records and metrics. Workshop passes `TRACEPARENT` to hkit
  CLI calls and reads hkit JSON; hkit never calls Workshop.

## Integration model

- Works as a monorepo citizen: per-app `.harness/<app>/config.yaml` and per-app verify
  rules. `hkit` stays at the root paths; Workshop lives in `projects/orchestrator/`.
- Consumers call `hkit` through CLI/JSON only. No library dependency, no NIF, no
  shared process.
- A consumer may be absent: `hkit` is optional. If it is missing, the consumer
  skips it or falls back. Workshop (the owner's layer) may depend on hkit; the Agent
  and hkit do not depend on Workshop.
- `hkit` exposes stable JSON Schemas (`schemas/*.json`). Consumers validate against
  them.
- Heavy deterministic work in `hkit` (Rust) can inspire or be reused as separate
  Rust NIFs by other projects, but that reuse is independent of coupling to `hkit`.

## Artisanal composition

- Each repo declares its own `.harness/config.yaml` (legacy `harness.yaml`) plus packs.
- Conventions, rules, skills, hooks, and profiles live in the repo; `hkit` supplies
  portable per-stack guidance and composes those files per repo.
- Capability tiers (`frontier` / `middle` / `local`) and routing profiles (`budget` /
  `normal` / `fast`) with metrics are per repo (SPEC-H59).

## Role in the factory pipeline

- Supplies the deterministic stages: SPEC check anchors, TASKS contract, JUDGE evidence
  and VERIFIER/BASELINE where it is pure policy or comparison. No model loop.
- Supplies portable craft guidance and the model capability catalog/profiles used to
  choose models per role.
- Sits at the bottom of the decision ladder (INTENT-V2 §2.3): deterministic floor and
  policy first, eval/outcome data for local-trained classifiers next; JEV/Cleff is the
  cheap middle layer; pure LLM comes last.
- `hkit verify` proves rules; `hkit-judge*` scores PRs; the repo owns its local craft.
- How hkit, the Agent and Workshop fit together (responsibilities, flow, degradation):
  [INTENT-V2 §4.3](../INTENT-V2.md).

## Per-stack craft

- Portable guidance per stack follows the best practices of that stack: Rust follows
  the Google Rust practices plus project conventions; Python, TypeScript and Elixir
  follow their idiomatic guides and design patterns. These guides shape architecture,
  patterns and checks in each app.
- Future (open-items 8–9): knowledge packs grounded in real docs (official docs and
  standards) with citations, provenance, version and preference adaptation; evaluate
  whether decisions improve and tokens drop.

## Validation — is it really artisanal and does it improve with use?

0. **Dogfood / local install first (owner decision):** decouple hkit from this repo,
   install it locally (for example `~/.local/bin/hkit` via `hkit install-user`), and
   validate it on real repos. It must work from any repo. hkit's own dogfood baseline is
   the first baseline; then baseline types follow owner priority (software, platform,
   AI engineer artifacts).
1. **Cold start:** a fresh repo builds its harness from zero with hkit, runs one real
   task, and we measure tokens per change, defect escape and time to green.
2. **Removal test:** ablate each feature; delete it when it shows no measured value.
3. **Usage ratchet:** real use produces evidence (Bronze -> Gold), evidence produces
   proposals, proposals are A/B measured and promoted only with owner approval
   (SPEC-H59/H60, `dream --once`). More use gives more evidence, not more code by default.

## Self-improvement

- Evidence -> classify (project config vs core defect) -> shadow/A-B proposal ->
  approval -> redacted core issue draft.
- `--once` only. No auto-merge of core changes. The owner records promotion.
- Reference: [karpathy/autoresearch](https://github.com/karpathy/autoresearch),
  adapted to harness improvement: one small editable surface (harness artifacts, not
  code), a fixed experiment budget, one clear metric, propose -> run -> measure ->
  keep/discard, experiment log, human edits the program/instructions and promotes.
  Input evidence comes from real usage of our Agent and other agents (pi, opencode)
  through observability data; no core auto-edit.

## Insights from real sessions (LLMH + agentsview, 30d)

- Multi-agent real: opencode, pi, claude, antigravity, freebuff, codex. Validates portability.
- Cache hit 98.6% ($10.7k saved vs $1.1k spent). Token economy is real and measurable.
- Bash ~60% of tool calls. Context budget and tool hints matter.
- Compactions ~0.5/session. Context overflow is recurring pain.
- Plan mode 0% usage: processes (Design Gate + verify) replace it; consistent with vision.
- Subagents 0.175/session: orchestration underused; must be easy.
- 7 distinct skills used: skill system has traction.
- Tool retry 0.0008: low. Quality grades mostly A/B.

## Naming: the Barulho Universe

The project adopts a Brazilian bar-music metaphor for its components:
- **barulho** (noise) = the harness toolkit repo + Rust core/CLI — makes itself heard across any repo.
- **baixo** (bass) = the Elixir orchestrator/runtime — holds the harmony and tempo, like OTP supervision.
- **cavaco** (cavaquinho) = the minimal extensible Elixir agent — the rhythm guitar, small but essential.
- **clave** (clave) = the secrets vault — the key that unlocks the rhythm, encrypts credentials, injects at runtime.
- **afina** (tunes) = the adaptive harness — bootstrap (`init`/`attach`) and evolution (`dream`, self-improvement), like tuning an instrument before and during the show.
- `data-ml` stays `data-ml` (package rename optional, low priority).

This naming replaces "hkit", "workshop", "orchestrator" across code, config, docs, skills, and installed shims.
Each rename spec (R2–R5) updates ALL references with grep-based and REAL verification ACs.
R1 (cavaco) is tracked in SPEC-H73.

## Non-goals

- No agent loop, no model inference, no ownership of a tool registry.
- No auto-merge, no daemon, no network service.
- No coupling to Elixir or to any single runtime.
