# Self-dogfood (MVP-3 prep)

Experimento adicional e reprodutível para avaliar o Gauntlet em tarefas pequenas
controladas, sem tocar `src/` do app.

## O que é real vs. determinístico

- **Real:** checks `pytest -q`, reviewers determinísticos reais (`gauntlet.reviewers`),
  loop/artefatos/redaction/guardrails do Gauntlet, histórico por rodada, report/summary.
- **Determinístico/controlado:** o "builder" é um comando que aplica um patch ruim na
  rodada 1 e o fix correto na rodada 2+ (via `GAUNTLET_ROUND`). Isso simula convergência;
  não é um agente LLM real.
- **Custo:** injetado via `cost.*` (não medido).

## Como rodar

```bash
cd apps/gauntlet
uv run python experiments/self_dogfood/run_self_dogfood.py
# saída: experiments/self_dogfood/results/results.json
```

## Métricas/GATE

- **SD1/SD2 (convergência):** baseline não converge; Gauntlet converge com checks verdes;
  reviews reais escritos por rodada; histórico de rodadas visível em `summary.md` e
  `report --format json`; custo reportado.
- **SD3 (guardrail de escopo):** builder produz mudança fora do escopo permitido; Gauntlet
  escala com `ESCALATE/SCOPE_VIOLATION` (evidência auditável), mantendo histórico/report.

Exit 0 = PASS quando todas as expectativas por tarefa passam.
