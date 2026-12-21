---
type: Reference
id: REF-WORKSHOP-INTENT
title: "Workshop intent — referência"
description: "Funções públicas, uso e notas de implementação do slice `intent`."
rag_index: false
tags: [reference, workshop, intent]
related:
  - docs/reference/workshop/README.md
  - docs/INDEX.md
updated: 2026-12-20T00:00:00Z
---

# Workshop `intent` — referência

Ciclo intent → design → JUDGE → materialização de tasks.

Índice: [referência do Workshop](README.md). Fonte de cada função tem link direto para o arquivo.

## Uso e implementação

```elixir
alias Workshop.Intent.Workflow
{:ok, _} = Workflow.record_intent(intent_id, contract_params, meta)
{:ok, _} = Workflow.submit_design(intent_id, packet_params, meta)
{:ok, _} = Workflow.judge(intent_id, packet_params, verdicts, meta)
{:ok, tasks} = Workflow.materialize(intent_id, packet_params, meta)
```

Implementação:

- `IntentContract` valida o contrato de intenção; `blocking_unanswered/1` lista perguntas
  bloqueantes sem resposta.
- `DesignPacket` valida o pacote de design; `all_tasks_have_acs/1` exige AC em cada task.
- `JudgeGate` só deixa materializar tasks com veredito PASS do JUDGE (SPEC-H62 T12).
- `Workflow` publica cada etapa no `EventLog`; nada é materializado antes do JUDGE.

## `Workshop.Intent.AcContract`

Fonte: [`../../../projects/orchestrator/lib/workshop/intent/ac_contract.ex`](../../../projects/orchestrator/lib/workshop/intent/ac_contract.ex).

AC validation against schema loaded from file. Rejects unknown keys (additionalProperties: false). Pure function.

### Funções públicas

#### `Workshop.Intent.AcContract.validate/1`

```elixir
def validate(ac) when is_map(ac)
```

Implementação: [`ac_contract.ex:26`](../../../projects/orchestrator/lib/workshop/intent/ac_contract.ex#L26).

```elixir
@spec validate(map()) :: {:ok, map()} | {:error, :validation_failed, [String.t()]}
```

#### `Workshop.Intent.AcContract.validate_list/1`

```elixir
def validate_list(acs)
```

Implementação: [`ac_contract.ex:37`](../../../projects/orchestrator/lib/workshop/intent/ac_contract.ex#L37).

```elixir
@spec validate_list([map()]) :: {:ok, [map()]} | {:error, :validation_failed, [String.t()]}
```

## `Workshop.Intent.DesignPacket`

Fonte: [`../../../projects/orchestrator/lib/workshop/intent/design_packet.ex`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex).

Pure design packet: design, fr, nfr, stack, milestones, draft_tasks (acs, risk_class, depends), open_question_answers, design_agent_model. ACs validated via AcContract.

### Funções públicas

#### `Workshop.Intent.DesignPacket.new/1`

```elixir
def new(p)
```

Implementação: [`design_packet.ex:49`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex#L49).

```elixir
@spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]} | {:error, :ac_validation_failed, [String.t()]}
```

#### `Workshop.Intent.DesignPacket.new!/1`

```elixir
def new!(p)
```

Implementação: [`design_packet.ex:110`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex#L110).

```elixir
@spec new!(map()) :: t()
```

#### `Workshop.Intent.DesignPacket.has_critical_or_high_tasks/1`

```elixir
def has_critical_or_high_tasks(p)
```

Implementação: [`design_packet.ex:116`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex#L116).

```elixir
@spec has_critical_or_high_tasks(t()) :: boolean()
```

#### `Workshop.Intent.DesignPacket.all_tasks_have_acs/1`

```elixir
def all_tasks_have_acs(p)
```

Implementação: [`design_packet.ex:120`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex#L120).

```elixir
@spec all_tasks_have_acs(t()) :: boolean()
```

#### `Workshop.Intent.DesignPacket.family/1`

```elixir
def family(p)
```

Implementação: [`design_packet.ex:127`](../../../projects/orchestrator/lib/workshop/intent/design_packet.ex#L127).

```elixir
@spec family(t()) :: String.t()
```

## `Workshop.Intent.IntentContract`

Fonte: [`../../../projects/orchestrator/lib/workshop/intent/intent_contract.ex`](../../../projects/orchestrator/lib/workshop/intent/intent_contract.ex).

Pure intent contract with goal, users, context, constraints, success, non_goals, assumptions, open_questions (blocking, answer). understood?/1 false while any blocking unanswered.

### Funções públicas

#### `Workshop.Intent.IntentContract.new/1`

```elixir
def new(p)
```

Implementação: [`intent_contract.ex:45`](../../../projects/orchestrator/lib/workshop/intent/intent_contract.ex#L45).

```elixir
@spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]}
```

#### `Workshop.Intent.IntentContract.understood?/1`

```elixir
def understood?(c)
```

Implementação: [`intent_contract.ex:53`](../../../projects/orchestrator/lib/workshop/intent/intent_contract.ex#L53).

```elixir
@spec understood?(t()) :: boolean()
```

#### `Workshop.Intent.IntentContract.blocking_unanswered/1`

```elixir
def blocking_unanswered(c)
```

Implementação: [`intent_contract.ex:60`](../../../projects/orchestrator/lib/workshop/intent/intent_contract.ex#L60).

```elixir
@spec blocking_unanswered(t()) :: [q()]
```

## `Workshop.Intent.JudgeGate`

Fonte: [`../../../projects/orchestrator/lib/workshop/intent/judge_gate.ex`](../../../projects/orchestrator/lib/workshop/intent/judge_gate.ex).

Pure JUDGE gate: deterministic rubric + System-2 validation_verdict (different model family) + human approval for critical/high. Returns :pass | {:needs_changes, reasons} | {:escalate, reason}. After 2 non-pass rounds -> escalate. materialize_tasks/2 only after PASS.

### Funções públicas

#### `Workshop.Intent.JudgeGate.decide/4`

```elixir
def decide(p, vs, round \\ 0, human \\ false)
```

Implementação: [`judge_gate.ex:18`](../../../projects/orchestrator/lib/workshop/intent/judge_gate.ex#L18).

```elixir
@spec decide(DesignPacket.t(), [vv()], non_neg_integer(), boolean()) :: decision()
```

#### `Workshop.Intent.JudgeGate.materialize_tasks/2`

```elixir
def materialize_tasks(p, :pass)
```

Implementação: [`judge_gate.ex:109`](../../../projects/orchestrator/lib/workshop/intent/judge_gate.ex#L109).

```elixir
@spec materialize_tasks(DesignPacket.t(), decision()) :: {:ok, [map()]} | {:error, :judge_not_passed, String.t()}
```

## `Workshop.Intent.Workflow`

Fonte: [`../../../projects/orchestrator/lib/workshop/intent/workflow.ex`](../../../projects/orchestrator/lib/workshop/intent/workflow.ex).

I/O edge: records intent/design/judge events to EventLog. JudgeGate stays pure.

### Funções públicas

#### `Workshop.Intent.Workflow.record_intent/4`

```elixir
def record_intent(intent_id, contract_params, meta \\ %{}, event_log \\ EventLog)
```

Implementação: [`workflow.ex:13`](../../../projects/orchestrator/lib/workshop/intent/workflow.ex#L13).

```elixir
@spec record_intent(String.t(), map(), map(), atom()) :: {:ok, map()} | {:error, term}
```

#### `Workshop.Intent.Workflow.submit_design/4`

```elixir
def submit_design(intent_id, packet_params, meta \\ %{}, event_log \\ EventLog)
```

Implementação: [`workflow.ex:52`](../../../projects/orchestrator/lib/workshop/intent/workflow.ex#L52).

```elixir
@spec submit_design(String.t(), map(), map(), atom()) :: {:ok, map()} | {:error, :intent_not_understood | term}
```

#### `Workshop.Intent.Workflow.judge/5`

```elixir
def judge(intent_id, packet_params, verdicts, meta \\ %{}, event_log \\ EventLog)
```

Implementação: [`workflow.ex:84`](../../../projects/orchestrator/lib/workshop/intent/workflow.ex#L84).

```elixir
@spec judge(String.t(), map(), [JudgeGate.vv()], map(), atom()) :: {:ok, map()} | {:error, term}
```

#### `Workshop.Intent.Workflow.materialize/4`

```elixir
def materialize(intent_id, packet_params, meta \\ %{}, event_log \\ EventLog)
```

Implementação: [`workflow.ex:151`](../../../projects/orchestrator/lib/workshop/intent/workflow.ex#L151).

```elixir
@spec materialize(String.t(), map(), map(), atom()) :: {:ok, [map()]} | {:error, :judge_not_passed | term}
```

