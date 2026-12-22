# Agent feature matrix — what major agents have (planning research)

Date: 2026-12-21. Sources: official docs and repos read on this date:
[Claude Code](https://code.claude.com/docs/en/features-overview),
[plugins](https://code.claude.com/docs/en/plugins/overview),
[mods](https://code.claude.com/docs/en/plugins/mods/overview),
[Antigravity](https://antigravity.google/docs/agent-features),
[subagents](https://antigravity.google/docs/subagents),
[pi](https://github.com/earendil-works/pi),
[opencode](https://opencode.ai/docs/),
[a0lite](https://github.com/agent0ai/a0lite),
[Codex](https://developers.openai.com/codex/concepts/customization).

## Matrix

Legend: Y = supported, P = partial / needs a plugin, - = not found.

| Feature | Claude Code | Antigravity | pi | opencode | a0lite | Codex |
| --- | --- | --- | --- | --- | --- | --- |
| Instructions hierarchy (`CLAUDE.md` / `AGENTS.md`, closer wins) | Y (both; AGENTS.md via built-in mod) | Y (rules) | Y | Y (instructions) | Y (DOX hierarchy, trust) | Y |
| Rules / workflows | Y (rules, workflows) | Y (rules, workflows) | P (prompt templates) | Y (instructions, commands) | Y (prompts, skills) | Y (AGENTS.md) |
| Skills (`SKILL.md`, progressive disclosure, Agent Skills spec) | Y | Y | Y | Y | Y | Y |
| Slash commands / prompt templates | Y | Y | Y | Y | Y (commands) | Y |
| Subagents (isolated context, custom defs, parallel, per-agent tools/model) | Y | Y (dynamic, tool-defined, worktrees) | - (by design; build via package) | Y (agent mode `subagent`) | - (one chat per process; ACP) | Y |
| Hooks (lifecycle: tool, prompt, session, edit) | Y (shell/HTTP/MCP/LLM/subagent/async) | Y (JSON hooks) | Y (events) | Y (plugins) | Y (extensions) | Y (command/MCP hooks) |
| Mods / event handlers that observe, rewrite or answer core events (incl. UI render) | Y (JS/TS mods) | P | Y (extensions) | Y (plugins: server/TUI/GUI) | Y (extensions wrap/replace every crossroad) | P |
| Plugins / packages installed as one unit | Y (plugin dir + manifest) | Y (skills marketplace) | Y (npm/git/local packages) | Y (npm/github plugins) | Y (plugins, Lite index) | P (MCP, skills) |
| Marketplace / catalog | Y (marketplace repo, `/plugin`) | Y (skills download) | Y (npm/git sources) | Y (community) | Y (Lite index) | Y (skills/MCP dirs) |
| MCP (local + remote, auth) | Y | Y | Y | Y | Y (plugin) | Y |
| Permissions / modes | Y (`default`, `acceptEdits`, `plan`, `auto`, `dontAsk`, `bypassPermissions`) | Y (`request-review`, `auto`, granular allow) | Y (trust, tool gating) | Y (allow/deny/ask rules) | Y (trust per folder) | Y (auto, read-only, full, custom) |
| Memory (auto notes across sessions) | Y (auto memory + `MEMORY.md`) | Y (knowledge) | P (sessions) | P | Y (sessions, files) | Y (memories) |
| Sessions, resume, compaction | Y | Y | Y | Y | Y (one chat per process) | Y |
| Undo / snapshots / checkpoints | Y (checkpoints, rewind) | P (diffs) | P (git) | Y (`/undo`, `/redo`, snapshots) | P (files) | P (git) |
| Background tasks / async / scheduled | Y (background sessions, `/tasks`) | Y (async tasks, cron) | Y (RPC, session control) | Y | P (ACP) | Y (cloud tasks) |
| Server / RPC / SDK / headless | Y (headless, Agent SDK) | Y (app/CLI, remote agents) | Y (RPC, TS SDK) | Y (server, TS SDK, web UI) | Y (ACP, `a0lite <cmd>`) | Y (SDK, app-server) |
| Web UI | Y (claude.ai/code, desktop, IDE) | Y (app, web IDE) | - (TUI) | Y (web UI from same server, mobile) | - (terminal) | Y (web, mobile) |
| Sandbox / browser / visual verification | P (sandbox, no built-in browser) | Y (browser, artifacts, recordings) | P (container docs) | Y (browser) | Y (OS sandbox) | Y (sandbox) |
| Config scope hierarchy + trust | Y (user/project/local) | Y (projects) | Y (user/project, trust) | Y (global/project) | Y (closest root wins, mirror tree) | Y (profiles, config) |

## What Workshop has today

`projects/orchestrator` has `Workshop.Extensions` (`register/2`, `run/2`, `load/1` of
`.exs` hooks), one agent loop with 8 tool names (terminal, write_file, edit_file,
read_file, search, task_get, verify, fast_check), a prompt that mentions `AGENTS.md`,
and `Workshop.Agent.External` to call another agent. It does **not** load `AGENTS.md`,
skills, rules, commands, subagents, MCP, modes or memory, and has no package format,
marketplace, general server API or web UI; the only server surface is the owner Unix
socket channel host (`mix workshop.channel serve` with `Workshop.Channel.Broker`). So
the parity gap is real.

## Decisions for our Agent (owner direction + proposal)

- **Feature parity, as extensions.** The minimal core keeps only: model loop,
  providers, sessions, tool registry, extension/event bus, config scope loader,
  permission engine, server/RPC/events, transcript/compaction hooks. Everything
  else is an extension (built-in default or third-party): AGENTS.md/rules loaders,
  skills, subagents, commands/prompt templates, hooks/mods, plugins/packages,
  MCP client, memory, checkpoints/undo, formatters, sandbox/browser tools,
  scheduling/background, web UI, hkit bridge.
- **Mods-like interface (owner likes Claude mods).** Event handlers can observe,
  rewrite or answer core events: `tool.call`, `prompt.submit`, `model.request`,
  `session.start`, `compact`, `ui.render`. Order and precedence are defined; guards
  (permissions, hooks deny/ask) stay above mods; trust is explicit per scope.
- **Packages and marketplace.** One package format (manifest + skills + agents +
  hooks/mods + MCP + tools + config), installed from local path, git or registry.
  Conventions + validation + declared permissions + versioning + context-cost
  measurement. Start with a catalog/index (like Claude marketplaces / a0lite Lite
  index / pi packages); a hosted web marketplace comes later only if used.
- **Agent-first (owner requirement).** The Agent is designed to be used by other
  agents: API/RPC/CLI with JSON/events and exit codes is the primary surface;
  human TUI/web is one client among others. Needs a non-interactive/bare mode,
  addressable sessions, streamed events and machine-readable results. This was
  not explicit in the vision yet and is added now.
- **Web UI (separate open INTENT).** The server stays API-first (JSON + event
  stream). The stack is a separate open INTENT: research frameworks and trade-offs
  first. Current candidates: Elixir (Phoenix LiveView on the same OTP server), Rust
  (framework research), and a TypeScript SPA with bun as a client option. No choice
  now.
- **Skills with scripts and TS.** A skill is a directory: `SKILL.md` + `scripts/` +
  `references/` + `assets/`. `SKILL.md` advertises name, description and path only
  (progressive disclosure). Scripts are declared in the skill (entry + runner +
  permissions) and run as sandboxed child processes, never in the BEAM. In this
  monorepo our own skills write TypeScript and run with bun (pinned by mise).
  Third-party skills may ship other runners; the runner is declared and checked
  against policy, and a skill with undeclared scripts fails closed.
- **Monorepo tooling: mise + bun (owner decision).** mise pins toolchains and is the
  single command surface for tasks and guardrails (`mise run check`, `fmt`, `lint`,
  `test`, `workshop:check`). Small tools and scripts are TypeScript on bun, not bash.
  Hooks, verify and CI call the same mise tasks, so the gate cannot drift between
  local and CI.
- **Design inputs:** a0lite (tiny dispatching kernel, extensions that wrap other
  extensions, config mirror tree, trust, prompts in `prompts/`), pi (packages,
  RPC/SDK, extension events, durable session runtime), Claude (mods, plugin
  marketplace, permission modes, auto memory), Antigravity (dynamic subagents,
  artifacts, browser verification, scheduled tasks), opencode (server + web UI +
  SDK from one core, ordered permission rules), Codex (AGENTS.md, approval modes,
  sandbox, app-server/SDK).
