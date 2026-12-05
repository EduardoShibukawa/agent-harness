# Gauntlet

> **Gauntlet** é o app de orquestração multiagente do monorepo: um "super team" de agentes especializados que planeja, implementa, verifica, revisa e corrige mudanças de software com evidência auditável.

## Status

- **Fase:** MVP-1 completo. MVP-2 com **slice real no loop**: `review` entre `verify` e `decide`, config fail-closed, `reviews/<reviewer>.json`, guardrails no core e feedback no fix. Reviewers padrão são **reais e determinísticos** (heurísticas sobre diff/checks, stdlib, read-only; sem LLM). Adapter é plugável.
- **Local no monorepo:** `apps/gauntlet/`.
- **Relação com hkit:** Gauntlet **compõe** o hkit; não substitui o núcleo determinístico (`hooks`, `verify`, receipts, packs).

## Documentos

- [docs/VISION.md](docs/VISION.md) — visão final: o Super Team.
- [docs/ROADMAP.md](docs/ROADMAP.md) — fases MVP-1, MVP-2, MVP-3 e Fase X.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — fronteiras, componentes e contratos iniciais.
- [docs/MVP1_SPEC.md](docs/MVP1_SPEC.md) — especificação técnica do MVP-1 (CLI, config, artefatos, decisão, testes).
- [docs/MVP2_SPEC.md](docs/MVP2_SPEC.md) — especificação MVP-2 (reviewers read-only, guardrails, contrato, migração real vs. stub).
- [docs/EXPERIMENT_T1_T3.md](docs/EXPERIMENT_T1_T3.md) + [`experiments/`](experiments/) — como rodar T1–T3 (baseline vs. Gauntlet).
- [`experiments/mvp2/`](experiments/mvp2/) — dogfood MVP-2: baseline vs. Gauntlet+reviews (loop real + reviewers reais determinísticos).

## MVP-1 (como rodar/testar)

Stack: Python `>=3.11` + `uv`/`hatchling`; única dep runtime: `pyyaml`. O núcleo de decisão é puro (Sans-IO).

```bash
cd apps/gauntlet
uv venv && uv pip install -e '.[dev]'   # ou: uv sync

# testes e lint (61 testes determinísticos)
uv run pytest -q
uv run ruff check src tests experiments/mvp2 && uv run ruff format --check src tests experiments/mvp2

# dogfood MVP-2 (baseline vs. Gauntlet+reviews; reviewers reais determinísticos)
uv run python experiments/mvp2/run_dogfood.py

# CLI
uv run gauntlet --version
uv run gauntlet run --config gauntlet.example.yaml          # executa checks; PASS -> exit 0
uv run gauntlet run --config gauntlet.example.yaml --dry-run  # STOP/DRY_RUN, exit 1, sem executar
uv run gauntlet status                                       # lista runs (inclui score/risco)
uv run gauntlet status --json                                # lista runs como JSON
uv run gauntlet report --run-id <RUN_ID>                     # summary.md
uv run gauntlet report --run-id <RUN_ID> --format json       # summary JSON (inclui rounds/self_eval/plan)
uv run gauntlet report --run-id <RUN_ID> --round 1           # foco em uma rodada
uv run gauntlet report --run-id <RUN_ID> --format github     # markdown curto para CI
uv run gauntlet replay --run-id <RUN_ID> --json              # timeline por rodada (checks/review/self-eval/timing)
uv run gauntlet status --run-id <RUN_ID> --fail-on-pending-approval  # exit 1 se approval pendente/rejeitada
uv run gauntlet approve --run-id <RUN_ID> --actor you --note "ok"  # registra aprovação humana
uv run gauntlet reject  --run-id <RUN_ID> --actor you --note "..." # registra rejeição humana
uv run gauntlet memory --run-dir .storage/gauntlet/runs --json  # agregados do ledger
```

Exit codes: `0` = PASS, `1` = STOP/ESCALATE, `2` = config/uso inválido, `3` = erro interno.

Config de exemplo: [`gauntlet.example.yaml`](gauntlet.example.yaml) — copie para `gauntlet.yaml` e ajuste.
Artefatos de run ficam em `.storage/gauntlet/runs/<run-id>/` (nunca commitar). Cada run grava
`task.md`, `changes.patch`, `verify.json`, `decision.json` e `summary.md`, sempre redacionados.

### O que é real vs. limitado

| Item | Estado |
|---|---|
| `decide()` (PASS/FIX/ESCALATE/STOP/DRY_RUN/SCOPE_VIOLATION) + validação fail-closed | **real** (testado) |
| `RunStore` (escrita atômica, `run-id` imutável, redaction) | **real** |
| `Verifier` (`subprocess` + timeout, checks nomeados, `--dry-run`) | **real** |
| `run` (loop `build→verify→fix` + limites), `status`, `report`, exit codes | **real** |
| Builder/fix via `builder.command`/`fix_command`, `changes.patch` real (`git diff`), feedback `$GAUNTLET_FEEDBACK` | **real** (quando comando configurado; senão stub explícito) |
| Checagem de escopo no diff → `ESCALATE`/`SCOPE_VIOLATION` com evidência | **real** |
| Integração hkit (`hkit_verify: true` → check `hkit-verify`; binário ausente → exit `127`) | **real** |
| Custo USD (`spent_usd`) | **limitado**: injetado via `cost.*`, não medido; `0.0` = desconhecido |

O Gauntlet **não** embute um agente LLM e **não** mede custo por telemetria própria: o
comando de builder/fix e a injeção de custo são responsabilidade de quem configura o run.
Nenhuma alteração a `hkit-core`, `hkit-cli`, `data-ml` ou `schemas/`. Ver
[MVP1_SPEC.md §10](docs/MVP1_SPEC.md) para a lista completa e
[EXPERIMENT_T1_T3.md](docs/EXPERIMENT_T1_T3.md) para rodar o experimento.

## Modos de formação (slice MVP-3)

- `single`: 1 rodada de builder + verify determinístico, sem fix loop/review pesado/plan. Uso: tarefas simples com oráculo claro.
- `loop` (default): build→verify→(review opcional)→decide→fix, preservando o comportamento atual.
- `council_loop`: ativa estágio `plan/council` opcional antes do build e depois segue o loop. Uso: tarefas ambíguas que se beneficiam de síntese prévia.
- `auto`: seleção determinística (heurística, não ML) usando escopo/checks/budget/rounds e agregados de memória por modo quando disponíveis. Persiste `mode_requested/mode_selected/mode_reason`.

Critérios: checks determinísticos continuam sendo a fonte primária de verdade; council/plan é plugável e não substitui verificação. `best_of_n` é opt-in e só faz sentido com oráculo determinístico forte; vencedor é escolhido por checks PASS, depois menos rodadas. `best_of_n.isolation: copy|worktree` isola tentativas opt-in (`worktree` usa `git worktree --detach`, cleanup no finally; não é sandbox forte).

## Autoavaliação, memória e governança (slice)

- **Self-eval por rodada**: `self_eval.json` (latest) e `rounds/round-N/self_eval.json` com scorecard determinístico (checks pass rate, findings por severidade, escopo limpo, convergência/terminal, custo reportado, reason_code, sinais de risco, `recommendation`, `notes`, comparação com memória por modo, `stability/flaky_checks` por histórico entre rodadas). Sem LLM; score é heurístico.
- **Memória de runs**: ledger local append-only (`memory.jsonl` ao lado de `runs/`) com hash/título da task, mode, outcome, reason, rounds, reviews, custo, score. Consulte com `gauntlet memory --json`.
- **Governança/aprovação humana**: `policies.require_clean_scope`, `policies.max_critical_findings`, `policies.auto_merge=false` (fail-closed). Quando há ação sensível (`ESCALATE/STOP/policy/scope/critical`), grava `approval.json` com decisão humana requerida; **nunca auto-merge**. `report --format github` gera markdown curto para CI.

## MVP-2 (slice real no loop)

O MVP-2 insere `review` read-only entre `verify` e `decide`, com quatro reviewers
(correção, segurança, simplicidade, edge cases) e guardrails que preservam a precedência
determinística do MVP-1. `BLOCK` só é honorável com `severity: critical` + `reason_code` +
`evidence`; caso contrário é rebaixado a `CONCERN`. Nunca há auto-merge.

**Estado honesto:** estágio `review` é real em `src/gauntlet/loop.py` (config fail-closed,
`reviews/<reviewer>.json` e histórico `reviews/round-N/<reviewer>.json`, overlay no core,
feedback `$GAUNTLET_FEEDBACK`). Os reviewers padrão são **reais e determinísticos**
(`gauntlet.reviewers`): heurísticas conservadoras sobre diff/checks (sem LLM, sem cenários
fake). O adapter é plugável para reviewers externos futuros. Ver [MVP2_SPEC.md](docs/MVP2_SPEC.md)
e [`experiments/mvp2/`](experiments/mvp2/).

### Adapter plugável (reviewer LLM externo, opcional)

O contrato de review é por comando: o adapter recebe `GAUNTLET_REVIEWER` e
`GAUNTLET_REVIEW_INPUT` (JSON redacionado com task/diff/verify/criteria) e deve imprimir
um JSON no stdout com `schema_version, reviewer, verdict, severity, findings[], summary`.
Isso permite plugar um reviewer LLM externo **sem acoplar provider ao Gauntlet** e **sem
credencial hardcoded** (credenciais ficam no ambiente/comando externo). Falha, timeout ou
JSON inválido viram `ERROR` (fail-closed, não bloqueia nem aprova).

Exemplo ilustrativo (não acoplado):

```yaml
review:
  enabled: true
  adapter: "python tools/my_llm_reviewer.py {reviewer} $GAUNTLET_REVIEW_INPUT"
```

Default permanece `adapter: null` = reviewers determinísticos reais.

## Princípio

Mais agentes não é o objetivo. O objetivo é **mais qualidade por unidade de custo** em tarefas não-triviais, com gates determinísticos, papéis claros e parada explícita.
