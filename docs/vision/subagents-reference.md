# Declarative subagents — reference notes (planning)

Input for the Workshop SPEC. Scope: **Workshop's own agent only**. pi/opencode/claude
mapping is out of scope for the revamp.

## Common format (Claude Code and Antigravity styles)

- Markdown file with YAML frontmatter (`name`, `description` required) + Markdown body =
  system prompt.
- Loaded by project/user scope; invoked by the main session (coordinator) in an isolated
  context; returns a summary to the coordinator.
- Names unique. Files with missing required fields or bad YAML are skipped.

## Claude Code style

- Locations: `.claude/agents/` (project, walk up from CWD), `~/.claude/agents/` (user),
  plugin `agents/`, managed settings, `--agents` CLI JSON.
- Frontmatter: `name`, `description`, `tools`, `disallowedTools`, `model`
  (sonnet/opus/haiku/fable/ID/inherit), `permissionMode`, `maxTurns`,
  `autoCompactWindow`, `skills`, `mcpServers`, `hooks`, `memory` (user/project/local),
  `background`, `omitClaudeMd`, `effort`, `isolation` (worktree), `color`,
  `initialPrompt`, `experimental.cacheTtl`.
- Built-ins: Explore, Plan, general-purpose.
- Invocation: automatic delegation by description, or explicit `@agent-name`.
  Foreground/background. Resume subagents. Fork conversation.

## Antigravity style

- Locations: `.agents/agents/<name>.md` or `.agents/agents/<name>/agent.md` (workspace),
  `~/.gemini/config/agents/...` (global), plugins. Discovery manifest `agents.json`.
  `personal_customization_dir`.
- Frontmatter: `name`, `description`, `tools` (string[]), `excludeDefaultComponents`,
  `mainAgent`, `subagent`, `model` (inherit/flash/pro), `commandExecutionPolicy`
  (off/auto/eager/sandbox), `mcpServers`, `skills/plugins/rules/agents/hooks` (paths),
  reply via `send_message`.
- Built-ins: research, browser, image-generator, self.
- Lifecycle: running/idle/killed. Inter-agent messaging via conversation IDs. Nesting
  limit 10. Inherited permissions. Orchestrators: boost/swarm/teamwork. Mobile support.

## Workshop integration (planned)

- Workshop is the coordinator; subagents run in isolated context and return a summary.
- Workshop already has the extensions registry (`lib/workshop/extensions.ex`), the
  intent module and the `:tool_defs` hook (called in `agent/tools.ex`). Need
  `:tool_execute` for dynamic dispatch, and a decision on `:tools` vs `:tool_defs`
  naming in the refactor. Subagents become an extension capability.
- Workshop loads AGENTS.md/skills/rules/commands; subagents extend this with per-agent
  `.md` files.
- Per-agent tool allowlist, per-agent model routing (hkit route via CLI/JSON when
  present), trace per subagent span.
