# WS4 — Agent Catalogs (Cent AI, dsh, DeepSeek)

Session-option catalogs for three providers, written against Orca's
`agent-session-option-catalog` contract (the same shape the app's built-in
`catalog-providers/*.js` modules implement).

| File | Agent id | Models seeded | Discovery (`listModels`) |
|---|---|---|---|
| `agent-session-option-catalog-centai.js` | `centai` | `qwen3:8b-flash-free` (default), `qwen3:14b-free`, `qwen3:32b-free` | `curl -H "Authorization: Bearer $CENTAI_API_KEY" https://api.cent.ai/v1/models` |
| `agent-session-option-catalog-dsh.js` | `dsh` | `deepseek-chat` (default), `deepseek-coder` | `dsh-tui models list --json` |
| `agent-session-option-catalog-deepseek.js` | `omp` | `deepseek-chat` (default), `deepseek-coder`, `deepseek-reasoner` | `omp models --json` |

Shared plumbing lives in `agent-choice-cli-apply.js` (the `agentChoiceCliApply`
launch-argv encoding, `removeAgentArgs` conflict removal, and NDJSON /
`{data:[…]}` parsers). Tests: `catalog.test.js` (Node `node:test`, no
dependencies).

```bash
node --test harness/agent-catalogs/catalog.test.js   # 11 tests, <1 s
```

## Registration status (read this before expecting the picker to change)

**These catalogs are source-complete but not yet loaded by the running Orca
app.** Orca 1.4.x builds its agent picker catalogs from a static, in-app map:

- `out/shared/agent-session/options/agent-session-option-catalog.js` — `CATALOGS`
  (`antigravity`, `claude`, `codebuddy`, `codex`, `gemini`, `cursor`, `grok`,
  `muse`, `omp`) plus the two special cases (`opencode`, `pi`);
- `out/shared/agent-launch/catalog/tui-agent-config.js` — `TUI_AGENT_CONFIG`,
  the launch/detect commands per agent (this one already contains `dsh`).

There is **no plugin or extension contribution point that adds entries to these
maps**: `contributes.agentCatalogs` is not a recognized Orca manifest key (the
v2 manifest validates a fixed list of contribution points, and `agentHarnesses`
— the closest planned point — must currently be an empty array). An event named
`agent.catalog.register` does not exist in the app bundle.

Consequently:

- `orca agent installed` lists *installed agent CLIs* (detect commands on
  `PATH`), not catalogs. It already reports `dsh` because `dsh-tui`/`dsh` are
  installed; it will not list `centai` until a `centai` CLI exists and Orca
  knows its detect command.
- `orca agent list` lists *running/finished agent sessions*; it is not a model
  catalog surface and cannot show these rows.

### What upstream Orca needs (the future registration)

1. Add `centai` to `TUI_AGENT_CONFIG` (detect command, prompt injection mode)
   — only needed for a new agent id; `dsh` is already there.
2. Register the three catalogs in the `CATALOGS` map of
   `agent-session-option-catalog.js` (or land the extension point that lets a
   plugin contribute them), keyed `centai` / `dsh` / `deepseek` (the DeepSeek
   API rows target the existing `omp` launch path, so that one may register
   under `omp`).
3. Once registered, the launch picker picks up `models` immediately, and the
   `listModels` hook drives live discovery into the model menu.

No patch to `/Applications` was made (it would be overwritten on update and is
invasive); this directory is the drop-in source for that upstream change or for
a future `agentHarnesses`-style contribution.

## Model discovery, verified locally

- `dsh` — `dsh-tui models list --json` runs, but the installed adapter pins
  DSH runtime versions (`0.2.0-rc.2 … 0.2.1-rc.5`; installed is `0.2.2-rc.5`)
  and exits with `ADAPTER_UNAVAILABLE`. The catalog's parse therefore accepts
  the seeded fallback rows, and the static seed guarantees picker rows either
  way.
- `omp` — not installed on this machine (`omp: command not found`). The
  catalog keeps the documented `omp models --json` NDJSON contract and filters
  to `deepseek*` ids.
- Cent AI — no local CLI; discovery is a plain authenticated `curl` to
  `https://api.cent.ai/v1/models` (`CENTAI_API_KEY` from the environment, never
  hardcoded). The parse handles both a bare array and an OpenAI-style
  `{data: [...]}` payload.

`listModels.parse` for all three is covered by unit tests with recorded
payload shapes, so discovery wiring is testable before any of the providers is
reachable from this machine.

## hkit route integration notes

The harness repo's `crates/hkit-core` routing can treat these as discovered
providers once the catalogs are live: Cent AI rows are free-pool
(`cost_tier = 0`), while DeepSeek rows price from the provider's published
rates. The Rust side is out of scope for this worktree change; the catalog ids
here (`qwen3:8b-flash-free`, `deepseek-chat`, …) are the stable join keys for
`hkit route --pool … --free_only`.
