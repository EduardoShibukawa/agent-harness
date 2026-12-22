---
kind: spec
id: AH-I001-S01
intent: AH-I001
milestone: D1
title: "Piloto: uma fatia pelo runner, com patch, gates e medida"
state: running
priority: 2
depends_on: []
needs_mac: true
draft: S01-piloto-runner.draft.md
source: null
approval:
  by: owner
  at: 2026-12-22T14:06:29Z
  spec_hash: a1eafa207d07ba18d8f9f7a3b29b521898aa435573a1641bd39ebb0c744bdd7e
  evidence: chat:cmsg_01UxSukBWj4nVfUtqr2oC2zEXnZUcvwRTcxeYS2SSZZRLR
  quote: "aprovo vanos"   # resposta à pergunta "você aprova a SPEC AH-I001-S01 com essas escolhas?" (cmsg_01UxSukBWj4nVfUtqr2oC2zE2wr16xjMQFFZu8QkTJtQ1K)
pr: https://github.com/EduardoShibukawa/agent-harness/pull/79
updated: 2026-12-22
---

# AH-I001-S01 — Piloto do dogfood pelo runner

## Por que

Cobre o primeiro critério do AH-I001 e responde, com medida, o que nenhuma sessão do Orca
testou: worker local, pelo runner, sem o app.

## Escopo

Entra:
1. **Resultado utilizável do worker:** o job `dogfood` devolve um `worker_result`
   (`schemas/worker_result.schema.json`) e o patch da worktree no log do job, entre
   marcadores, porque a nuvem lê o log pela API mas não baixa o artefato.
2. **Medida real:** turnos, tempo e tokens vêm do `Workshop.Goal` (hoje os tokens chegam
   vazios), não do texto do worker.
3. **Falha rápida:** sem LLM local saudável, o job para antes de rodar o goal, com o motivo.
   Timeout e `max_tokens` do goal passam a vir de variável, para um modelo local mais lento.
4. **Orquestração pela nuvem:** a rodada do executor monta o brief (`templates/worker_brief.md`,
   1–2 arquivos, verificador com um assert por AC), dispara o job, lê o resultado, confere os
   arquivos fora do escopo, aplica o patch no branch da SPEC e deixa o CI julgar.
5. **Piloto:** uma fatia escolhida pelo owner (pergunta 2 do INTENT), 3 rodadas, com a tabela
   de medidas no PR.

Fica de fora: Orca `worker-start` no runner; mais de uma fatia por vez; trocar o modelo
padrão dos workers.

## Critérios de pronto

- [ ] O job `dogfood` publica `worker_result` válido e o patch no log; teste do plano cobre.
- [ ] Turnos, tempo e tokens não vazios no `result.json` de uma rodada real.
- [ ] Com o LLM local fora do ar, o job termina em menos de 1 min com erro claro.
- [ ] 3 rodadas do piloto: patch aplicado no PR da SPEC, CI verde ou falha explicada, tabela
      de medidas no PR.

## Gates

| Gate | Comando ou job | Onde | Passa quando |
|---|---|---|---|
| Testes do script e do Workshop | `test-harness`, `workshop:check` | cloud | verdes (fora a falha conhecida do `Workshop.AgentTest` até o #65 entrar) |
| Dogfood real | `agent-harness (Mac)`, job `dogfood` | mac | 3 rodadas com `result.json` completo |
| Escopo da fatia | revisão da nuvem sobre o patch | cloud | nada fora dos arquivos da fatia; nenhum teste removido ou aviso mascarado |

## Riscos e rollback

- O LLM local cai no meio: a rodada falha rápido e a fatia volta para a fila.
- Código escrito pelo modelo roda no Mac: só na worktree descartável, sem push e sem segredo;
  só branches deste repo; disparo só por quem tem escrita.
- Rollback: reverter o PR; o job continua só manual.

## Perguntas para o owner

As duas do INTENT AH-I001.
