---
type: Reference
id: REF-WORKSHOP-MIX
title: "Workshop mix — referência"
description: "Funções públicas, uso e notas de implementação do slice `mix`."
rag_index: false
tags: [reference, workshop, mix]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `mix` — referência

Todos os comandos `mix workshop.*` disponíveis hoje.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso

Todos os comandos rodam de `projects/orchestrator/`:

| Comando | Para que serve |
| --- | --- |
| `mix workshop.orchestrate --prompt P --workdir W --model M` | submete uma task ao orquestrador e espera o inbox |
| `mix workshop.agent --workdir W --prompt P --model M` | roda o agente embutido em um workdir |
| `mix workshop.agent --workdir W --agent external --command pi` | roda um agente externo |
| `mix workshop.chat --workdir W --model M` | chat interativo com o agente |
| `mix workshop.goal --goal G --workdir W --verify "mix test" --max-turns N` | loop até a verificação passar |
| `mix workshop.agent.trace --path T.json` | resume os spans de um trace |
| `mix workshop.agent.learn --workdir W` | agrega `.storage/agent_runs.jsonl` |
| `mix workshop.metrics.compare --a A.jsonl --b B.jsonl` | compara dois arquivos de runs |
| `mix workshop.setup --dry-run` / `--verify HASH` / `--apply --confirm HASH` | inspeciona, checa drift e aplica setup guardado |
| `mix workshop.demo --fixture PATH` | roda a fatia vertical completa sem chamar modelo |
| `mix workshop.gate --evidence FILE.json` | gate DoD fail-closed (exit 0 só em PASS) |
| `mix workshop.docs --files F1,F2 --repo R --json` | checa docs (frontmatter, INDEX, links) |
| `mix workshop.metrics --json --db DB --trace-dir DIR` | rollup de métricas |
| `mix workshop.answer ID resume|close --actor NOME` | registra resposta humana de escalação |
| `mix workshop.answer --merged SHA --task-id ID --actor NOME` | registra merge humano |
| `mix workshop.channel serve|mint|install-launchd` | host do canal, token e plist de launchd |
| `mix workshop.eval --agent NOME --task T --model M` | roda eval e grava resultado |

Cada task só usa `OptionParser` e chama o módulo `Workshop.*` correspondente; a regra de
negócio fica no módulo, não no task.

## `Mix.Tasks.Workshop.Agent`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.agent.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.ex).

Runs an agent on a workdir.

      mix workshop.agent --workdir PATH [--prompt TEXT] [--model MODEL]
      mix workshop.agent --workdir PATH --agent external [--command pi]

### Funções públicas

#### `Mix.Tasks.Workshop.Agent.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.agent.ex:13`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.ex#L13).

## `Mix.Tasks.Workshop.Agent.Learn`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.agent.learn.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.learn.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Agent.Learn.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.agent.learn.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.learn.ex#L6).

## `Mix.Tasks.Workshop.Agent.Trace`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.agent.trace.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.trace.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Agent.Trace.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.agent.trace.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.agent.trace.ex#L6).

## `Mix.Tasks.Workshop.Answer`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.answer.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.answer.ex).

mix workshop.answer <escalation_id> resume|close [--actor <name>]
  mix workshop.answer --merged <sha> --task-id <id> --actor <name>

  Records a human escalation answer, or a human merge. `merge.recorded` exists only through
  this human command; the workshop never auto-merges (SPEC-H62 §5, SPEC-H65).

### Funções públicas

#### `Mix.Tasks.Workshop.Answer.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.answer.ex:17`](../../../projects/orchestrator/lib/mix/tasks/workshop.answer.ex#L17).

#### `Mix.Tasks.Workshop.Answer.answer/4`

```elixir
def answer(escalation_id, answer, actor, event_log \\ EventLog)
```

Implementação: [`workshop.answer.ex:37`](../../../projects/orchestrator/lib/mix/tasks/workshop.answer.ex#L37).

```elixir
@spec answer(String.t(), String.t(), String.t(), atom() | pid()) :: {:ok, :resume | :close} | {:error, term()}
```

#### `Mix.Tasks.Workshop.Answer.record_merge/4`

```elixir
def record_merge(git_sha, task_id, actor, event_log \\ EventLog)
```

Implementação: [`workshop.answer.ex:44`](../../../projects/orchestrator/lib/mix/tasks/workshop.answer.ex#L44).

```elixir
@spec record_merge(String.t(), String.t() | nil, String.t() | nil, atom() | pid()) :: {:ok, map()} | {:error, :actor_required | :task_id_required | term()}
```

## `Mix.Tasks.Workshop.Channel`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex).

Owner-run host for the SPEC-H67 channel. `serve` listens on a Unix domain socket, checks
  the peer and socket permissions, forwards a JSON-line `{"token": ..., "request": {...}}` to
  `Workshop.Channel.Broker` and replies with a JSON receipt. `mint` prints a single-use
  dispatch token. `install-launchd` prints or copies the LaunchAgent plist; it never runs
  `launchctl` itself.

### Funções públicas

#### `Mix.Tasks.Workshop.Channel.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.channel.ex:32`](../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex#L32).

#### `Mix.Tasks.Workshop.Channel.start_serve/1`

```elixir
def start_serve(opts)
```

Implementação: [`workshop.channel.ex:44`](../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex#L44).

```elixir
@spec start_serve(keyword()) :: {:ok, map()} | {:error, term()}
```

#### `Mix.Tasks.Workshop.Channel.mint/1`

```elixir
def mint(opts)
```

Implementação: [`workshop.channel.ex:57`](../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex#L57).

```elixir
@spec mint(keyword()) :: {:ok, String.t()} | {:error, term()}
```

#### `Mix.Tasks.Workshop.Channel.install_launchd/1`

```elixir
def install_launchd(opts)
```

Implementação: [`workshop.channel.ex:72`](../../../projects/orchestrator/lib/mix/tasks/workshop.channel.ex#L72).

```elixir
@spec install_launchd(keyword()) :: {:ok, String.t()}
```

## `Mix.Tasks.Workshop.Chat`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.chat.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.chat.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Chat.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.chat.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.chat.ex#L6).

## `Mix.Tasks.Workshop.Demo`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.demo.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.demo.ex).

mix workshop.demo --fixture <git repo> — drives the SPEC-H62 first vertical slice:
  intent -> design -> JUDGE -> task -> sandboxed runner edit -> harness.fast_check ->
  harness.verify receipt -> AC verifier -> risk -> injected failure + escalation ->
  human answer -> local PR contract. No model calls, no push, never merges.

### Funções públicas

#### `Mix.Tasks.Workshop.Demo.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.demo.ex:26`](../../../projects/orchestrator/lib/mix/tasks/workshop.demo.ex#L26).

## `Mix.Tasks.Workshop.Docs`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.docs.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.docs.ex).

mix workshop.docs --files path1,path2 [--repo .] [--json] — docs role checks (SPEC-H65 §4).

  Reads the changed files and `docs/INDEX.md` from the repo, calls `Workshop.Verify.DocsCheck`
  and prints `{verdict, docs_only, findings}` as JSON. Exits 0 on PASS, 1 on FAIL, 2 on bad
  input. No network, no writes. Tucupi is consumed elsewhere via CLI/MCP only (AC-7).

### Funções públicas

#### `Mix.Tasks.Workshop.Docs.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.docs.ex:19`](../../../projects/orchestrator/lib/mix/tasks/workshop.docs.ex#L19).

#### `Mix.Tasks.Workshop.Docs.evaluate/1`

```elixir
def evaluate(opts)
```

Implementação: [`workshop.docs.ex:28`](../../../projects/orchestrator/lib/mix/tasks/workshop.docs.ex#L28).

```elixir
@spec evaluate(keyword()) :: {0 | 1 | 2, String.t()}
```

## `Mix.Tasks.Workshop.Eval`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.eval.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.eval.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Eval.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.eval.ex:7`](../../../projects/orchestrator/lib/mix/tasks/workshop.eval.ex#L7).

## `Mix.Tasks.Workshop.Gate`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.gate.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.gate.ex).

mix workshop.gate --evidence <file.json> — fail-closed Definition of Done gate.

  Maps the file's known string keys to the evidence `Workshop.Verify.DodGate` expects and
  prints the JSON result. Exits 0 only on PASS, 1 on FAIL, 2 if the file cannot be read.

### Funções públicas

#### `Mix.Tasks.Workshop.Gate.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.gate.ex:19`](../../../projects/orchestrator/lib/mix/tasks/workshop.gate.ex#L19).

#### `Mix.Tasks.Workshop.Gate.evaluate/1`

```elixir
def evaluate(path)
```

Implementação: [`workshop.gate.ex:29`](../../../projects/orchestrator/lib/mix/tasks/workshop.gate.ex#L29).

```elixir
@spec evaluate(String.t() | nil) :: {0 | 1 | 2, String.t()}
```

## `Mix.Tasks.Workshop.Goal`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.goal.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.goal.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Goal.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.goal.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.goal.ex#L6).

## `Mix.Tasks.Workshop.Metrics.Compare`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.compare.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.compare.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Metrics.Compare.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.metrics.compare.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.compare.ex#L6).

## `Mix.Tasks.Workshop.Metrics`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.ex).

mix workshop.metrics [--json] [--db <path>] [--trace-dir <path>]

### Funções públicas

#### `Mix.Tasks.Workshop.Metrics.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.metrics.ex:9`](../../../projects/orchestrator/lib/mix/tasks/workshop.metrics.ex#L9).

## `Mix.Tasks.Workshop.Orchestrate`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.orchestrate.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.orchestrate.ex).

### Funções públicas

#### `Mix.Tasks.Workshop.Orchestrate.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.orchestrate.ex:6`](../../../projects/orchestrator/lib/mix/tasks/workshop.orchestrate.ex#L6).

## `Mix.Tasks.Workshop.Setup`

Fonte: [`../../../projects/orchestrator/lib/mix/tasks/workshop.setup.ex`](../../../projects/orchestrator/lib/mix/tasks/workshop.setup.ex).

mix workshop.setup — inspect, plan, verify, guarded apply for CI/CD setup.

### Funções públicas

#### `Mix.Tasks.Workshop.Setup.run/1`

```elixir
def run(args)
```

Implementação: [`workshop.setup.ex:15`](../../../projects/orchestrator/lib/mix/tasks/workshop.setup.ex#L15).

