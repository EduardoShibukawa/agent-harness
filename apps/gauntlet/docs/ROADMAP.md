# Gauntlet — Roadmap (MVP-1/2/3/X)

Roadmap para construir o Gauntlet como app separado, compondo o hkit como chão determinístico.

## Métricas transversais

| Métrica | Definição | Sinal bom |
|---|---|---|
| Qualidade | checks verdes, achados críticos, regressões, aprovação humana | sobe vs. baseline |
| Custo | tokens, USD, tempo wall-clock | ganho justifica custo |
| Convergência | rodadas até parar, % dentro do budget | previsível |
| Coordenação | conflitos, retrabalho, handoffs falhos | cai com fronteiras claras |
| Utilidade | classes de tarefa onde vence agente único | guia ativação |

## MVP-1 — Loop mínimo verificável

**Objetivo:** provar o valor do loop `build -> verify -> fix`.

**Escopo:**
- CLI: `gauntlet run`, `gauntlet status`, `gauntlet report`.
- 1 Builder + verificação determinística configurável.
- Artefatos: `task.md`, `changes`, `verify.json`, `decision.json`, `summary.md`.
- Limites: `max_rounds`, `timeout`, `budget`.

**Critério de saída:**
- Checks passam; ou limite atingido com bloqueio explícito.

**Exit criteria:**
- 3 tarefas pequenas comparadas contra baseline agente único.
- >= 2/3 convergem com checks verdes.
- Relatório mostra custo, rodadas e motivo de parada.

## Ponte MVP-1 → MVP-2 (slice real entregue)

**Estado:** MVP-1 completo e validado (T1–T3: 3/3, GATE PASS). MVP-2 tem **slice real no loop**:
config `review` fail-closed, estágio `review` entre `verify` e `decide`, `reviews/<reviewer>.json`,
guardrails no core de decisão, feedback no fix. Reviewers padrão são **reais e determinísticos**
(`gauntlet.reviewers`, heurísticas sobre diff/checks, stdlib, read-only), com adapter plugável.

- Especificação: [MVP2_SPEC.md](MVP2_SPEC.md).
- Dogfood: `experiments/mvp2/run_dogfood.py` — GATE PASS (4/4 reviews, guardrails OK, 0 segredos).
- Lacunas: reviewer LLM/semântico opcional, histórico de reviews por rodada (MVP-3), calibração de falsos positivos.

## MVP-2 — Papéis especializados e review

**Objetivo:** cobrir falhas que checks determinísticos não pegam.

**Escopo (implementação futura — hoje apenas especificado):**
- Reviewers read-only: correção, segurança, simplicidade, edge cases.
- Etapa `review` entre `verify` e `decide`; feedback estruturado para a próxima rodada.
- Guardrails: `BLOCK` honorável só com `critical` + `reason_code` + `evidence`; precedência
  determinística preservada; sem auto-merge.
- Council leve opcional para tarefas ambíguas (fora do primeiro slice).
- Handoffs com contexto fresco e pacote mínimo.

**Critério de saída:**
- Checks verdes + sem achados críticos; ou limite atingido.

**Exit criteria:**
- Ganho mensurável vs. MVP-1 em tarefas médias.
- Overhead justificado por redução de retrabalho.

## MVP-3 — Orquestração robusta e paralelismo controlado

**Estado (slices entregues em apps/gauntlet):** `mode` (`single|loop|council_loop|auto` heurístico), estágio `plan/council` plugável (default off), `best_of_n` opt-in com oráculo determinístico e isolamento opcional por cópia de workdir, **self-eval determinístico por rodada** (score/riscos/recommendation/notas/memória), **memória local de runs** (`memory.jsonl` + `gauntlet memory`), **políticas auditáveis** (`require_clean_scope`, `max_critical_findings`, `auto_merge=false`), **approval workflow acionável por artefato/CLI** (`approval.json` pending/approved/rejected, `approve/reject`, `--fail-on-pending-approval`), **custo plugável determinístico** (`cost.command`, `cost.json` com origem), e **replay/observabilidade básica** (timeline por rodada, timing por rodada/check). Ainda faltam lanes paralelas reais, sandbox forte, aprovação externa integrada, replay/trace distribuído completo e medição real de provider/tokens.

**Objetivo:** escalar para tarefas maiores com segurança operacional.

**Escopo:**
- Lanes paralelas com ownership de arquivos (orchestrator-workers).
- Best-of-N só com oráculo automático forte. *(slice opt-in inicial entregue; falta calibração/políticas mais ricas)*
- Isolamento por worktree/sandbox e merge controlado.
- Observabilidade: trace por etapa, custo por rodada, replay.
- Políticas: allowlist, budgets por etapa, aprovação humana para ações sensíveis.

**Critério de saída:**
- Pipeline completo com evidência auditável.

**Exit criteria:**
- >= 1 tarefa multi-arquivo/multi-lane convergindo estável.
- Coordenação não anula ganho vs. baseline/MVP-2.

## Fase X — Super Team adaptativo

**Objetivo:** operar como Super Team adaptativo, confiável e econômico.

**Escopo:**
- Seleção dinâmica de formação por tarefa/risco/orçamento.
- Memória de runs e calibração por classe de problema.
- Benchmarks internos e regressão de qualidade/custo.
- Integração CI/PR com evidências e draft PR; sem auto-merge.
- Guardrails maduros: segurança, privacidade, governança de modelos, aprovação humana por risco.

**Estado-alvo:**
- O Gauntlet escolhe a formação certa automaticamente, entrega evidência auditável e melhora ao longo do tempo sem perder controle de custo e segurança.
