# Truthful spec audit — 2026-12-22

> Since this audit, each spec's status lives in its frontmatter `delivery` field (values below); `docs/INDEX.md` §3 is generated from it. This report is the dated evidence, not the live status.

Supersedes `2026-12-22-v2-reconciliation.md`, `2026-12-22-v2-capability-contract.md` and
`2026-12-22-v2-judge-alignment.md`, which contradict each other and the code.

## Definition of done (owner rule, 2026-12-22)

A spec or task is **verified** only when its behavior was exercised by a real run (the
ADLC VERIFIER acting on the real artifact: CLI, agent, API, with real input or a real
model), with a receipt and analysed metrics linked here. Passing tests alone mean
**implemented-unverified**. Status vocabulary: `draft` / `implemented-unverified` /
`verified`.

## Status from reading the code (no spec below is `verified` yet)

| Spec | App | Code reading | Status |
|---|---|---|---|
| H59 | hkit | T01–T05 committed | implemented-unverified |
| H60 | hkit | T01–T03 committed; T04 once-run report missing | partial |
| H61 | orchestrator | T02 policy done; T03/T04 missing | partial |
| H62 | workshop | T00–T15 committed | implemented-unverified |
| H63 | hkit | T01–T02 only | partial |
| H64 | workshop | CI workflow done; auto-merge gates T05–T07 missing | partial |
| H65 | workshop | T01–T07 committed; T08 metrics unclear | implemented-unverified |
| H66 | hkit | T01–T03 done; T04–T08 missing | partial |
| H67 | agent | T01–T06 channel broker done; T07 missing | implemented-unverified |
| H68 | agent | `Workshop.Agent` real OpenAI-compatible calls | implemented-unverified |
| H69 | hkit | `hkit graph` | implemented-unverified |
| H70 | hkit | hints/JSON | implemented-unverified |
| H71 | agent | goal loop; crashes without `--verify`, substring `DONE`, drops last verifier output | partial, buggy |
| H72 | hkit | `.harness` config merge | implemented-unverified |
| H73 | agent | tools empty, server never runs loop, `Agent.*` clashes with Elixir `Agent` | stub |
| H74 | workshop | `Pipeline.Judge` always `:pass` (fail-open), dogfood slice no-op | stub |
| H75 | hkit | baseline gate inverted + string compare; metrics hard-coded | partial, buggy |
| H76 | workshop | intake/inbox persist to files; server never started; no tests | partial |
| H77 | workshop | keyword classifier, no JEV, pass-through audit | stub |
| H78 | agent | memory modules untested, no tasks | stub |
| H79 | hkit | move done; no frontmatter/task; risk/docs globs miss `docs/apps/*/specs` | partial |

## Fail-open defects (P0)

1. Risk and docs-check globs match only `docs/specs/` (`crates/hkit-core/src/risk.rs`,
   `projects/orchestrator/lib/workshop/risk.ex`, `verify/docs_check.ex`).
2. H75 baseline gate: string comparison, inverted direction, no tamper check, seeds on
   failing verify, exits before JSON.
3. `Pipeline.Judge` and the demo judge return PASS unconditionally.
4. `Agent.*` modules shadow Elixir's built-in `Agent` (hidden by
   `ignore_module_conflict`).
5. API keys are passed to curl in argv (visible in `ps`); `HG-SECRET-ARGV` misses
   `nvapi-` keys; `Agent.Auth` reads `~/.claude/settings.json`.

Fix order and verification plan: `.storage/handoff/GOAL.md` (overnight plan).
