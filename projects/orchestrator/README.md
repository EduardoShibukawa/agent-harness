# Workshop

Elixir runtime for the agent-harness orchestrator (SPEC-H61..H68). Vertical-slice Mix app,
Elixir 1.20 + OTP 29.2, warnings-as-errors.

Run every command from `projects/orchestrator/`.

## Run Checks

```bash
mise run workshop:check
```

This fetches deps, checks formatting, compiles with warnings-as-errors, and runs tests.

Focused alternatives:

```bash
mix format --check-formatted
mix compile --warnings-as-errors
mix test
```

## Orchestrator

`Workshop.Orchestrator` submits tasks, runs one process per task, keeps a durable inbox per
`task_id`, and writes events to `.storage/orchestrator/state.db`.

Mix wrapper:

```bash
mix workshop.orchestrate --prompt "Create hello.txt with hello" --workdir /tmp/w --model openai/gpt-4o-mini
```

Elixir API (see `.storage/orca/adlc_dogfood.exs` for a full example):

```elixir
{:ok, _} = Application.ensure_all_started(:workshop)
{:ok, orch} = Workshop.Orchestrator.start_link(event_log: Workshop.State.EventLog)

id = Workshop.Orchestrator.submit(%{prompt: "...", workdir: wd, model: model}, orch)
msgs = Workshop.Orchestrator.wait_task(id, 0, 120_000, orch)
inbox = Workshop.Orchestrator.inbox_task(id, 0, orch)
```

Main functions:

- `submit(spec, server)`: starts a task; `spec` has `:prompt`, `:workdir`, `:model`.
- `status(task_id, server)`: current state of one task.
- `inbox(cursor, server)` / `inbox_task(task_id, cursor, server)`: durable messages by cursor.
- `wait_task(task_id, cursor, timeout, server)`: waits for this task only.
- `resume(server)`: recovers pending tasks after a restart.

The inbox is a shared durable stream. Tasks are isolated by `task_id` and get separate workdirs.

## Agent

`Workshop.Agent` is the built-in coding agent. It calls an OpenAI-compatible API (default
`https://openrouter.ai/api/v1`). Read `OPENAI_API_KEY` from the env or from the macOS keychain
item `openrouter_api_key`. Set `OPENAI_API_BASE` to change the provider.

```bash
mix workshop.agent --workdir PATH --prompt "Create hello.txt" --model openai/gpt-4o-mini
mix workshop.agent --workdir PATH --agent external --command pi --prompt "Fix the test"
mix workshop.chat --workdir PATH --model openai/gpt-4o-mini
mix workshop.agent.trace --path PATH/.traces/agent_<id>.json
mix workshop.agent.learn --workdir PATH
mix workshop.metrics.compare --a runs_a.jsonl --b runs_b.jsonl
```

Tools: `read_file`, `search`, `edit_file`, `write_file`, `terminal`. Guards block
`git restore`, `git checkout`, `git reset`, and truncation. Each run writes a trace under
`<workdir>/.traces/` and one record in `<workdir>/.storage/agent_runs.jsonl`.

Goal loop with a verify gate:

```bash
mix workshop.goal --goal "Make mix test pass" --workdir PATH --verify "mix test" --max-turns 5
```

Goal state is stored in `<workdir>/.storage/goal.json`.

## ADLC

The ADLC flow is: intent -> design packet -> JUDGE gate -> tasks -> sandboxed runner ->
`harness.fast_check` / `harness.verify` receipt -> AC verifier -> risk -> escalation ->
PR contract. The workshop never pushes and never auto-merges.

```bash
mix workshop.setup --dry-run                 # inspect repo and print setup plan hash
mix workshop.setup --verify <plan_hash>      # read-back drift check
mix workshop.setup --apply --confirm <hash>  # guarded; apply is not implemented in MVP

mix workshop.demo --fixture PATH             # full first vertical slice, no model calls
mix workshop.answer <escalation_id> resume --actor owner
mix workshop.answer --merged <sha> --task-id <id> --actor owner

mix workshop.gate --evidence evidence.json   # fail-closed DoD gate, exit 0 only on PASS
mix workshop.docs --files docs/INDEX.md --repo ../.. --json
mix workshop.metrics --json --db .storage/orchestrator/state.db --trace-dir .storage/orchestrator/traces

mix workshop.channel serve|mint|install-launchd
mix workshop.eval --agent <name> --task <task> --model <model>
```

Policy `Workshop.Tasks.Policy` sets autonomy per risk: `critical`/unknown -> L1, others -> L2,
L3 only with measured evidence, L4 always `{:error, :L4_HARD_OFF}`.

## Dogfood

From `projects/orchestrator/`:

```bash
mix run ../../.storage/orca/adlc_dogfood.exs
```

Exit code 0 only when all 16 checks pass. The script needs one usable model and network access.
