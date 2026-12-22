---
kind: intent
id: AH-I001
title: "Dogfood: o agent-harness executa as próprias SPECs com modelo local no Mac"
state: done            # open | aligning | active | done | dropped
priority: 2
requested_at: 2026-12-22
source: "chat do owner, 2026-12-22"
milestones:
  - id: D1
    title: "primeira fatia pelo runner, medida"
    specs: [AH-I001-S01]
updated: 2026-12-22
---

# AH-I001 — Dogfood como executor de SPECs

> Leia junto [`docs/intent.md`](../../docs/intent.md), [`intents/README.md`](../README.md) e
> [`intents/EXECUTOR.md`](../EXECUTOR.md).

## Objetivo

Usar o próprio agent-harness em dogfood para executar e validar SPECs: a sessão do Claude
Duet na nuvem orquestra, e o runner do Mac roda workers locais. *(owner, 2026-12-22)*

## Contexto

Consulta às sessões ativas do Orca em 2026-12-22 (8 sessões, 5 responderam):
- Ninguém rodou um worker com modelo local, pelo runner, sem o app do Orca aberto.
- `orca ... worker-start` depende do runtime do app (já deu `runtime_unavailable`);
  `mix workshop.goal` é um processo comum e não precisa do app. Consenso: no runner, usar o
  `workshop.goal`; o Orca fica para sessões interativas.
- Fatias que funcionaram com modelo na nuvem: 1–4 arquivos, até ~300 linhas de diff, 4–5
  turnos, 33–60 min. Com modelo local: 8k–16k tokens de contexto é seguro.
- Hoje o `workshop.goal` deixa a mudança sem commit, não gera `worker_result`, e os tokens no
  `goal.json` vêm vazios.
- Falhas recentes: timeout de 1 h, turnos esgotados sem resposta final, texto nil do modelo,
  401 registrado como `no_answer`, verificador que olhava só parte do código, worker que
  pulou teste obrigatório, worker que propôs `#[allow(dead_code)]`, worker que descreveu o
  próprio modelo errado.

## Critérios de pronto

- [x] Uma fatia real de uma SPEC aprovada sai do runner como patch, passa nos gates do PR e
      entra no PR da SPEC, sem ninguém abrir o Mac.
- [x] Cada rodada mede sucesso, turnos, tempo e tokens, medidos pelo harness e não pelo que o
      worker diz.
- [x] Com o modelo local fora do ar, a rodada falha rápido e diz por quê.

Evidence (closed 2026-12-22): the pilot slice ran through the runner and landed in #79
(three rounds, r2 patch applied, CI green); turns, time and tokens come from `goal.json`
(#72, #79); the fail-fast check (`llm-health`, 5 s) was proven by an end-to-end run with the
local LLM down outside the Mac (exit in 0.05 s, #72), not on the runner, because the job
starts the local serve itself. Owner's confirmation: his standing instruction to go with
Claude's recommendations unless it is a real blocker or an architecture decision
(chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEMtwiDaWYccN2eckFNtyUwK).

## Restrições

- Um job de GPU por vez, sob o lock; nunca um segundo servidor de LLM.
- O worker não escreve fora da worktree descartável, não faz push e não vê segredo; a nuvem
  confere todo arquivo fora do escopo da fatia e rejeita teste removido, verificador
  enfraquecido ou aviso mascarado.

## Perguntas abertas

| # | Pergunta | Bloqueante | Resposta |
|---|---|---|---|
| 1 | Qual LLM local o dogfood usa: o `serve` do llm-homelab (qwen4) ou o Ollama do Orca? | sim | **Padrão, não escolha do owner:** ele aprovou a S01 sem escolher (2026-12-22, chat). Fica o `serve` do llm-homelab (qwen4), um só modelo na GPU. O owner pode trocar aqui. |
| 2 | Qual fatia vira o piloto (de uma SPEC já aprovada, ou uma tarefa pequena escolhida por você)? | sim | **Padrão, não escolha do owner:** uma parte pequena de SPEC aprovada, escolhida por Claude: o item 3 desta S01 na parte "timeout e `max_tokens` do goal por variável" (`projects/orchestrator`, 1–2 arquivos e teste). O resto da S01 é feito na nuvem antes do piloto. |

## SPECs

| SPEC | Título | Estado | Depende de |
|---|---|---|---|
| [AH-I001-S01](S01-piloto-runner.spec.md) | Piloto: uma fatia pelo runner, com patch, gates e medida | done | — |
