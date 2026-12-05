# Experimento T1–T3 — baseline vs. Gauntlet

Protocolo determinístico (sem LLM-judge) para medir se o loop `build→verify→fix` com
feedback convergir em tarefas não-triviais onde um único agente falha. O "agente" é um
adapter que aplica patches pré-definidos por rodada — a comparação é sobre o **mecanismo**
(feedback + gates + parada), não sobre qualidade de modelo.

## Pergunta

Um único attempt ingênuo (baseline) falha os checks. O loop do Gauntlet, com feedback
entre rodadas e limites explícitos, consegue convergir com checks verdes, custo/rodadas
reportados e zero segredos nos artefatos?

## Cenários

| ID | Tarefa | Arquivos tocados | Teste |
|---|---|---|---|
| T1 | Bug off-by-one em `take_last_n` | `sample_lib.py` (1) | 1 teste |
| T2 | Validação de entrada faltante (`parse_port`) | `validate.py` (1) | 2 testes |
| T3 | Refatoração preservando API pública (`Money`/`format_brl`) | `models.py`, `formatting.py` (2) | 1 teste |

Cada tarefa tem um repo git temporário com commit inicial e um check determinístico
(`python -m pytest -q`). Os estágios do builder são:

- **estágio 0** — tentativa ingênua (usada pelo baseline de agente único);
- **estágio 1** — correção completa (alcançada pelo loop na rodada 2 via `$GAUNTLET_ROUND`).

O checker valida exit code `0` **e** tokens de saída (`1 passed` / `2 passed`).

## Como rodar

```bash
cd apps/gauntlet
uv run python experiments/run_experiment.py --out experiments/results
```

Para limpar e repetir: `rm -rf experiments/results && uv run python experiments/run_experiment.py`.
O diretório de saída é gitignored (`.storage/` e `experiments/results*` não devem ser commitados).

Saída:

- `<out>/results.json` — métricas por tarefa + gate agregado.
- `<out>/<TID>/repo/` — repo fixture com o diff aplicado.
- `<out>/<TID>/gauntlet-runs/<run-id>/` — artefatos reais do run (task, patch, verify, decision, summary).

## Métricas coletadas (por tarefa)

- `baseline.converged` — o attempt único passou no check?
- `gauntlet.outcome` / `reason_code` — decisão final (ex.: `PASS`/`CHECKS_GREEN`).
- `gauntlet.rounds` — rodadas até convergir (inj×`per_round`).
- `gauntlet.checks_passed` — checks verdes no artefato `verify.json`.
- `gauntlet.cost_reported_usd` — `spent_usd + per_round_usd × rounds`.
- `gauntlet.cost_in_summary` — custo aparece em `summary.md` (custo honesto).
- `gauntlet.secret_leaks` — tokens falsos semeados (prefixos `sk-`/`ghp_` falsos) que vazaram para artefatos.
- `gauntlet.converged` — `PASS` **e** checks verdes.

## Gate de saída

`PASS` somente se **todas** as condições:

1. `>= 2/3` tarefas convergem (`gauntlet.converged`);
2. custo e rodadas reportados em pelo menos um artefato por tarefa;
3. **zero** segredos vazando em artefatos (invariante 2).

O runner imprime o veredito e retorna `0` (PASS) ou `1` (FAIL).

## Resultado de referência (execução local)

```
Experimento: 3/3 convergiram; segredos=0; custo reportado=True; GATE=PASS
```

Baseline: `0/3` convergem (todas as tentativas ingênuas falham). Gauntlet: `3/3` convergem
na rodada 2, todas com `PASS`/`CHECKS_GREEN`, custo `0.35 USD` reportado em `summary.md`
e nenhum vazamento de segredo. Isoladamente, cada tarefa também passa no gate `>= 2/3`.

## Limitações (honestidade)

- O "agente" é determinístico; o experimento **não** mede comportamento de LLM real nem
  compara modelos — ele valida o mecanismo de feedback/limites do loop.
- Custo é **injetado** (`cost.*`), não medido por telemetria; `0.0` significaria desconhecido.
- O gate é um critério de sanidade do MVP, não uma prova estatística (n=3, sem amostragem).
- `hkit_verify` está desligado nos fixtures (o binário hkit pode não estar presente); a
  integração é coberta por `tests/test_verifier.py` e `tests/test_loop.py`.
