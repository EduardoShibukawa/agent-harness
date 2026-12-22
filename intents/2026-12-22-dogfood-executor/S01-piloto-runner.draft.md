---
kind: draft
spec: AH-I001-S01
updated: 2026-12-22
---

# DRAFT de AH-I001-S01

| # | Tarefa | Critério de aceite | Onde roda | Depende de |
|---|---|---|---|---|
| 1 | `mac_runner_job.ts dogfood`: gera `worker_result` e imprime o patch entre marcadores | teste do plano e de um goal falso | cloud | — |
| 2 | `Workshop.Goal`: tokens por turno somados no `goal.json` | teste do Workshop | cloud | — |
| 3 | Falha rápida sem LLM local; timeout e `max_tokens` por variável | teste com servidor ausente | cloud | — |
| 4 | Passo de dogfood no EXECUTOR.md: brief, disparo, leitura do log, conferência de escopo, aplicar o patch | doc revisado | cloud | 1 |
| 5 | Piloto: 3 rodadas da fatia escolhida | `result.json` completo; tabela no PR | mac | 1–4 no `main` |
