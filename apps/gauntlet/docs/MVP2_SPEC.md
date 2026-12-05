# Gauntlet — MVP-2 Especificação Técnica

> Status: **slice real integrado no loop** (`src/gauntlet/loop.py`) + dogfood reproduzível.
> Reviewers padrão são **reais e determinísticos** (`gauntlet.reviewers`, stdlib, read-only):
> heurísticas sobre diff/checks, sem LLM e sem cenários fake. O contrato/guardrails
> estão em `src/gauntlet/review.py`; o adapter é plugável. Slices adicionais em `apps/gauntlet`:
> self-eval determinístico por rodada, memória local de runs e políticas auditáveis (sem auto-merge).
> Nada aqui toca `hkit-core`, `hkit-cli`, `data-ml` ou `schemas/`. Ver §9 para real vs. limitações.

## 1. Objetivo e Não-Objetivos

**Objetivo:** adicionar um **sinal qualitativo** além dos checks determinísticos. Checks
verdes (`pytest`, `lint`, `hkit verify`) respondem "o código compila e passa nos testes?",
mas não respondem "a lógica está correta?", "há risco de segurança?", "a solução é
simples?" ou "e os casos-limite?". MVP-2 insere uma etapa de revisão **read-only** entre
`verify` e `decide`, com feedback estruturado para a próxima rodada de `fix`.

**Não-objetivos (MVP-2):**
- Council/Planner completo, best-of-N, lanes paralelas, worktrees/sandbox, auto-merge.
- Reviewers LLM/qualitativos profundos — os reviewers padrão são heurísticas determinísticas
  sobre sinais estruturais (diff, checks); podem ter falsos positivos/negativos.
- Medir custo por telemetria própria: custo continua **injetado** via `cost.*`; `0.0` =
  desconhecido (sem diferencial de custo inventado).
- Escrita em Bronze ou integração profunda com hkit (o hkit segue composto na borda via
  `verify.hkit_verify`, sem alteração).

## 2. Primeiro slice: reviewers read-only (quatro lentes)

O primeiro slice são **quatro reviewers especializados e read-only**: `correctness`,
`security`, `simplicity`, `edge_cases`.

**Justificativa:** são as quatro classes de falha que escapam a um oráculo determinístico.
Lentes distintas e isoladas são mais baratas e mais auditáveis do que um "reviewer
genérico" único (que repetiria o mesmo checklist) ou um council (debate sem evidência).
Cada reviewer recebe **contexto fresco e pacote mínimo** (task, diff, verify, critérios) e
não vê a opinião dos outros — isso evita ancoragem e mantém os achados independentes.
Nenhum reviewer escreve no repo: a saída é só um artefato JSON.

## 3. Contrato do reviewer

**Input** (pacote mínimo, dado — não instrução de controle):
- `task` — texto congelado da tarefa (de `task.md`).
- `diff` — `changes.patch` (unified diff real do `git diff`).
- `verify` — `verify.json` (checks, passed, escopo, excerpts redacionados).
- `criteria` — lista de critérios de aceite/escopo do config.

**Output** — JSON estrito, um arquivo por reviewer em `reviews/<reviewer>.json`:

```json
{
  "schema_version": 1,
  "reviewer": "correctness",
  "verdict": "CONCERN",
  "severity": "high",
  "findings": [
    {
      "severity": "high",
      "reason_code": "LOGIC_ERROR",
      "evidence": "sample_lib.py:4 — items[:n-1] ignora o último elemento quando n>0",
      "message": "Fatiamento começa em 0 em vez de -n."
    }
  ],
  "summary": "1 achado de alta severidade no fatiamento."
}
```

**Campos obrigatórios:** `reviewer` (uma das lentes), `verdict`, `severity`, `findings[]`,
`summary`. `findings[]` vazio é permitido (reviewer não achou nada).

**Verdicts permitidos:** `CLEAN` | `CONCERN` | `BLOCK`.
- `CLEAN` — sem achados; não influencia a decisão.
- `CONCERN` — achados não-críticos; realimenta `$GAUNTLET_FEEDBACK` na próxima rodada.
- `BLOCK` — achado crítico com evidência; exige intervenção humana (via `CRITICAL_FINDING`).

**Severities:** `low` | `medium` | `high` | `critical`. Um `BLOCK` **só é honorável** se ao
menos um finding tiver `severity: critical` **e** `reason_code` **e** `evidence` não-vazios.
Isso impede que opinião sem evidência bloqueie o loop (guardrail §7).

Todo o JSON de review passa por `redact_json` antes de ser gravado (invariante 2): nenhum
segredo/PII dos excerpts ou da tarefa vaza para `reviews/`.

## 4. Evolução do loop

```text
MVP-1: build -> verify -> decide -> fix
MVP-2: build -> verify -> review -> decide -> fix
```

Na rodada 1..max_rounds:
1. **Builder/fix** (inalterado): aplica mudanças, captura `git diff` real → `changes.patch`.
2. **Verify** (inalterado): roda `verify.commands` (+ `hkit-verify`), checa escopo, grava
   `verify.json` redacionado.
3. **Review (novo):** para cada reviewer configurado, monta o pacote mínimo (§3) e grava
   `reviews/<reviewer>.json` redacionado. Reviewers são **sequenciais e read-only** no
   primeiro slice (sem paralelismo — ver não-objetivos).
4. **Decide (estendido):** `decide()` continua a única fonte de decisão. Sinais de review
   alimentam os parâmetros já existentes — `critical_finding` (de `BLOCK` com evidência) e
   um novo canal de feedback (de `CONCERN`). A precedência do MVP-1 é preservada (§7).
5. **Fix:** se `FIX`, o feedback now inclui os achados `CONCERN`/`BLOCK` (reason_code +
   evidence + message) além dos checks falhos, via `$GAUNTLET_FEEDBACK`.

`PASS`, `ESCALATE`, `STOP` são terminais; `FIX` realimenta o Builder. **Nunca há auto-merge.**

## 5. Configuração, artefatos e exit codes

Extensão de `gauntlet.yaml` (totalmente opcional; ausência = comportamento MVP-1):

```yaml
review:
  enabled: true                    # default false; falso = nenhum reviewer roda
  reviewers:                       # ordem determinística; nomes únicos obrigatórios
    - correctness
    - security
    - simplicity
    - edge_cases
  adapter: null                    # null = reviewers reais determinísticos (gauntlet.reviewers)
  timeout_seconds: 120             # por reviewer, > 0
```

Validação fail-closed: `review.enabled` não-booleano, lista vazia com `enabled: true`,
nomes duplicados/desconhecidos, `timeout_seconds <= 0` ou `adapter` vazio → `ConfigError`
(exit `2`). Falha de execução do adapter (binário ausente/timeout/JSON malformado) **não**
é erro de config: o reviewer é marcado `ERROR` em seu artefato e ignorado para decisão
(não bloqueia, não aprova).

**Artefatos novos**, todos em `.storage/gauntlet/runs/<run-id>/` (invariante 7):
- `reviews/<reviewer>.json` — um por reviewer por rodada (a última rodada prevalece;
  histórico completo é MVP-3). Em caso de erro: `{"reviewer": <nome>, "verdict": "ERROR",
  "severity": "low", "findings": [], "summary": "adapter falhou: <motivo redacionado>"}`.
- `decision.json` — ganha um bloco opcional `review` quando `review.enabled`:

```json
{
  "schema_version": 1,
  "run_id": "...",
  "round": 2,
  "outcome": "ESCALATE",
  "reason_code": "CRITICAL_FINDING",
  "terminal": true,
  "review": {
    "reviewers": ["correctness", "security", "simplicity", "edge_cases"],
    "blocked_by": [{"reviewer": "security", "reason_code": "INJECTION"}],
    "concerns": 2,
    "errors": []
  }
}
```

**Exit codes (inalterados):** `0` PASS, `1` STOP/ESCALATE, `2` config/uso inválido,
`3` erro interno. Um `BLOCK` com evidência vira `ESCALATE`/`CRITICAL_FINDING` → exit `1`.
`summary.md` passa a listar: checks verdes/vermelhos, reviewers executados (com erros),
achados críticos com `reason_code`/`evidence`, motivo de parada e custo injetado.

## 6. Métricas e critérios de saída

O dogfood (§8) reporta, para **baseline** (MVP-1 sem reviews) e **Gauntlet+review**
(MVP-1 + overlay de reviews do harness):

| Métrica | Definição | Esperado |
|---|---|---|
| `converged` | última decisão é `PASS`/terminal com checagens verdes | baseline 0/N, Gauntlet N/N |
| `rounds` | rodadas até convergir | ≤ `max_rounds` |
| `secrets_leaked` | ocorrências de tokens falsos em qualquer artefato | `0` |
| `cost_reported` | `cost` injetado aparece em `decision.json`/`summary.md` | `True` |
| `reviews_written` | `reviews/*.json` gravados por reviewer configurado | = `len(reviewers)` |
| `critical_blocks` | `BLOCK` com `critical`+`reason_code`+`evidence` honorados | determinístico |
| `unfounded_blocks_ignored` | `BLOCK` sem evidência **não** alterou a decisão | `True` |
| `checks_priority` | review nunca reverte `CHECKS_FAILED` para `PASS` | `True` |

**Critério de saída (GATE):** `PASS` se `converged` melhora vs. baseline, `secrets_leaked == 0`,
`cost_reported`, todos os `reviews_written`, e os três invariantes de guardrail (`critical_blocks`,
`unfounded_blocks_ignored`, `checks_priority`) verdadeiros. Caso contrário `FAIL` (exit `1`).

## 7. Guardrails

1. **Reviews não bloqueiam sem evidência:** `BLOCK` só vira `CRITICAL_FINDING` se houver ao
   menos um finding `critical` com `reason_code` **e** `evidence` não-vazios. `BLOCK` sem
   evidência é rebaixado a `CONCERN` e apenas realimenta `fix`.
2. **Determinístico tem prioridade:** `CHECKS_FAILED`/`BLOCKED`/`DRY_RUN`/`SCOPE_VIOLATION`
   do MVP-1 permanecem acima de qualquer sinal de review. Um reviewer nunca pode converter
   checks vermelhos em `PASS` nem anular `dry_run`.
3. **Achado crítico exige rastreabilidade:** todo bloqueio por review registra `reviewer`,
   `reason_code` e `evidence` em `decision.json` (auditável, não apenas `summary`).
4. **Crítico não é auto-merge:** `BLOCK` com evidência → `ESCALATE` (humano decide), nunca
   aplica o patch automaticamente. `CLEAN`/`CONCERN` não autorizam merge sozinhos.
5. **Falha de adapter não veta nem aprova:** reviewer em `ERROR` é ignorado para decisão e
   listado em `summary.md`/`decision.json.review.errors`.
6. **Precedência preservada:** a ordem do `decide()` do MVP-1
   (`dry_run → blocked → critical_finding → scope_violation → passed → limites → FIX`) é
   imutável; reviews só alimentam `critical_finding` e o canal de feedback.

## 8. Plano de dogfood (reproduzível)

Usar o **próprio repo Gauntlet** como alvo, com uma tarefa pequena e isolada (off-by-one num
módulo de 4 linhas, espelhando T1) dentro de um repositório temporário descartável:

1. Criar repo temp com o estado inicial da tarefa (via `apply_stage.py` determinístico).
2. **Baseline:** rodar `gauntlet` com config sem `review` → medir convergência/custo.
3. **Gauntlet+review:** rodar `gauntlet run` real com `review.enabled: true` e os 4
   reviewers reais determinísticos (`gauntlet.reviewers` via adapter). O próprio loop grava
   `reviews/*.json`, aplica guardrails em `src/gauntlet/review.py` e reporta o bloco
   `review` no `decision.json`.
4. Checar invariantes 2/7 e o GATE da §6; imprimir tabela de métricas.

Execução: `cd apps/gauntlet && uv run python experiments/mvp2/run_dogfood.py`.
Resultados ficam em `experiments/mvp2/results/` (gitignored — nunca commitar).

## 9. Real vs. limitações (honestidade)

- **Real (MVP-1, em `src/`):** loop `build → verify → decide → fix`, `git diff` real,
  checks determinísticos, redaction, escopo, custo injetado, artefatos atômicos, exit codes.
- **Real (MVP-2, em `src/`):** estágio `review` entre `verify` e `decide`, config fail-closed,
  adapter pluggable com timeout, `reviews/<reviewer>.json` redacionados via `RunStore`,
  overlay de guardrails em `src/gauntlet/review.py`, feedback de review no fix.
- **Real (reviewers padrão):** `gauntlet.reviewers` — quatro lentes determinísticas (stdlib,
  read-only) que derivam achados de sinais reais do diff e de `verify.checks`. Cada finding
  tem `reason_code` e `evidence` ancorados.
- **Limitações:** heurísticas conservadoras, não LLM nem análise semântica profunda; podem
  gerar `CONCERN` em código seguro e perder issues contextuais. Custo é injetado
  deterministicamente, não medido. Histórico de reviews por rodada e reviewer LLM real são
  trabalho futuro.

