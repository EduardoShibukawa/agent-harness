# Dogfood — MVP-2 (reviewers reais e determinísticos)

Este diretório roda um **dogfood reproduzível** do MVP-2 do Gauntlet: usa a task T1
(off-by-one, 1 arquivo) do repo para comparar **baseline (MVP-1)** com
**Gauntlet + reviews**, reportando métricas auditáveis. Ver
[`docs/MVP2_SPEC.md`](../../docs/MVP2_SPEC.md).

> **Honestidade:** os reviewers são **determinísticos reais** (`gauntlet.reviewers`,
> stdlib, read-only), não LLMs nem julgamento qualitativo. Cada achado deriva de um
> sinal real do diff/check e carrega `reason_code` + `evidence` ancorados. O loop em
> `src/` é real e já executa a etapa `review` (config fail-closed, adapter com timeout,
> `reviews/` via `RunStore` redacionada). Guardrails puros vivem em `src/gauntlet/review.py`.
> Nada aqui altera `hkit-core`, `hkit-cli`, `data-ml` ou `schemas/`.

## Arquivos

| Arquivo | Papel |
|---|---|
| `run_dogfood.py` | Runner: cria repo temp, roda baseline + `gauntlet run` real, lê artefatos, verifica guardrails e imprime o GATE |
| `example_config.yaml` | Config ilustrativa com o bloco `review:` apontando para os reviewers reais |
| `results/` | Saída gerada (gitignored — nunca commitar) |

## Como rodar

```bash
cd apps/gauntlet
uv run python experiments/mvp2/run_dogfood.py
# saída: results/results.json + results/gauntlet-runs/<run-id>/
```

O runner:
1. Cria um repo git temporário com o estado inicial de T1 (idempotente entre execuções).
2. **Baseline:** aplica só a tentativa ingênua e roda o check (deve falhar → não convergido).
3. **Gauntlet+review:** executa o loop real (`gauntlet run`) com builder/fix staged,
   escopo, custo injetado e os 4 reviewers reais; o próprio loop grava
   `reviews/<reviewer>.json` redacionados e realimenta `decision.json`/`summary.md`.
4. Verifica os guardrails de forma isolada, checa redaction de um segredo semeado no
   diff e imprime o GATE.

## GATE (tudo deve ser verdadeiro)

- baseline **não** converge (0/1); Gauntlet+review **PASS** (1/1).
- `reviews/*.json` escritos para os 4 reviewers pelo loop real.
- zero segredos vazando em qualquer artefato (`sk-fake…`, `ghp_fake…`, `TOKEN=…`).
- o reviewer `security` detecta o segredo semeado (`HARDCODED_SECRET`).
- custo injetado reportado no `summary.md`.
- guardrails: `BLOCK` sem evidência é ignorado; `BLOCK` com `critical`+`reason_code`+
  `evidence` vira `ESCALATE`/`CRITICAL_FINDING`; precedência determinística preservada
  (`DRY_RUN` não é revertido); nenhum auto-merge.

Exit `0` = GATE PASS, `1` = GATE FAIL. Resultados em `results/results.json`.

## Limitações (honestidade)

- São heurísticas conservadoras sobre sinais estruturais (diff, checks), **não** LLMs
  nem análise semântica profunda: podem gerar `CONCERN` em código seguro e não
  substituem revisão humana.
- O custo é **injetado deterministicamente** (`cost.*`), não medido de um provedor real.
- Os estágios do builder são patches pré-definidos (`apply_stage.py`), não um agente real.
