---
type: Index
id: REF-WORKSHOP
title: "Workshop (Elixir) — referência de funções, uso e implementação"
description: "Referência do Workshop/ADLC: todos os módulos, funções públicas, uso e notas de implementação, gerada do código em 2026-12-20."
rag_index: false
tags: [reference, workshop, adlc, elixir]
related:
  - docs/INDEX.md
  - docs/status/ESTADO-ATUAL.md
  - projects/orchestrator/README.md
updated: 2026-12-20T00:00:00Z
---

# Workshop — referência

Esta pasta tem um doc por slice do Workshop (Elixir), com **todas as funções públicas**,
assinatura, tipos (`@spec`), `@doc` quando existe e link para a linha do código fonte.
O crawl foi feito a partir de `projects/orchestrator/lib` em 2026-12-20.

## O que cada doc traz

- `@moduledoc` do módulo: contrato e regras.
- Para cada função pública: `Módulo.função/aridade`, assinatura da primeira cláusula,
  `@spec` e link `arquivo:linha` para a implementação.
- Seção de callbacks internos (ex.: `handle_call`, `init` do GenServer) para quem for mexer.
- Onde indicado: seção "Uso" com exemplo de chamada e "Implementação" com detalhes.

## Índice por slice

| Slice | Módulos | Doc |
| --- | --- | --- |
| Core | `Workshop.Orchestrator`, `Workshop.Agent`, `Workshop.Goal`, `Workshop.Extensions`, `Workshop.Risk`, `Workshop.Application` | [core.md](core.md) |
| Agent | `Workshop.Agent.External`, `Workshop.Agent.Tools` | [agent.md](agent.md) |
| Capabilities | `Registry`, `Envelope`, `Receipt`, `Repo` | [capabilities.md](capabilities.md) |
| Channel | `Broker`, `DenialSuite`, `Observe`, `Peer`, `Registry`, `Token`, `TrustedTree`, `Worktree` | [channel.md](channel.md) |
| Escalation | `Packet`, `Queue` | [escalation.md](escalation.md) |
| Eval | `Runner`, `Recorder` | [eval.md](eval.md) |
| Harness | `Hkit`, `FastCheck` | [harness.md](harness.md) |
| Intent | `IntentContract`, `DesignPacket`, `AcContract`, `JudgeGate`, `Workflow` | [intent.md](intent.md) |
| Merge | `Outcome`, `Failure` | [merge.md](merge.md) |
| Metrics | `Dictionary`, `Projection` | [metrics.md](metrics.md) |
| Mix tasks | Todos os comandos `mix workshop.*` | [mix.md](mix.md) |
| Review | `PrContract` | [review.md](review.md) |
| Roles | `Cards` | [roles.md](roles.md) |
| Sandbox | `Host`, `OsProfile`, `RunnerClient`, `RunnerMain`, `ScriptPolicy` | [sandbox.md](sandbox.md) |
| Setup | `Inspect`, `Plan` | [setup.md](setup.md) |
| State | `EventLog`, `Projection`, `Redactor`, `Path` | [state.md](state.md) |
| Tasks | `Policy`, `Runner`, `Supervisor` | [tasks.md](tasks.md) |
| Trace | `Context`, `Span` | [trace.md](trace.md) |
| Verify | `AcVerifier`, `DocsCheck`, `DodGate` | [verify.md](verify.md) |

Para comandos e exemplos de fluxo, veja também o
[README do orquestrador](../../../projects/orchestrator/README.md) e a seção "Como usar" em
[ESTADO-ATUAL](../../status/ESTADO-ATUAL.md).

## Cobertura e limites

- As docs cobrem as funções públicas de 56 módulos em `projects/orchestrator/lib`.
- Funções privadas (`defp`) não aparecem; o link para o fonte cobre a leitura.
- `mix workshop.*` está em [mix.md](mix.md); a lógica fica nos módulos `Workshop.*` linkados nele.
- Quando o código mudar, a referência pode ficar velha; o link de linha é a checagem rápida.
