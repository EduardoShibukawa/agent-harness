# Gauntlet — Arquitetura Inicial

## Posição no monorepo

Gauntlet é um app separado em `apps/gauntlet/`. Ele compõe o hkit, mas não invade as invariantes do hkit.

```text
agent-harness/
  crates/hkit-core/        # chão determinístico, Sans-IO
  crates/hkit-cli/         # CLI/hook/verify/adapters
  data-ml/                 # medallion/judge/calibração opt-in
  schemas/                 # contratos compartilhados versionados
  apps/
    gauntlet/              # app de orquestração Super Team
      docs/
      src/                 # a definir no MVP-1
      tests/
```

## Fronteiras

- **hkit fornece:** hooks, `hkit verify`, receipts/blake3, packs, intel, políticas determinísticas.
- **Gauntlet fornece:** orquestração de papéis, budgets, loop de correção, artefatos de run, relatórios, seleção de formação.
- **Regra:** `hkit-core` e `hkit-cli` não dependem de Gauntlet. Gauntlet pode depender de contratos/CLI/schemas estáveis.

## Componentes alvo

| Componente | Responsabilidade |
|---|---|
| **Orchestrator/Coach** | Escolhe formação, budget e stop conditions. |
| **Planner/Council** | Gera plano/propostas quando necessário. |
| **Builder** | Aplica mudanças no escopo. |
| **Verifier** | Executa checks determinísticos e coleta evidência. |
| **Reviewer Pool** | Revisões especializadas read-only. |
| **Judge/Composer** | Consolida sinais e decide PASS/FIX/ESCALATE/STOP. |
| **Run Store** | Persiste artefatos auditáveis por run/rodada. |
| **Policy Engine** | Aplica budgets, allowlists, approvals e redaction. |

## Artefatos de run (MVP-1 alvo)

```text
.storage/gauntlet/runs/<run-id>/
  task.md
  plan.json              # opcional pós-MVP-1
  changes.patch
  verify.json
  reviews/               # pós-MVP-1
  decision.json
  summary.md
```

## Contratos iniciais

- **Input:** tarefa, escopo, comandos de verificação, budget/limites.
- **Output:** decisão final + evidências + motivo de parada.
- **Decisão:** `PASS | FIX | ESCALATE | STOP`.
- **Stop conditions:** checks verdes; sem achados críticos; limite de rodadas; timeout; budget; bloqueio externo.

## Decisões em aberto

- Stack do MVP-1 (Python/TS/Rust) — escolher pelo menor custo de iteração e integração com hkit.
- Formato de config (`gauntlet.yaml`?) e schema versionado.
- Como integrar com worktrees/sandboxes do hkit no MVP-3.
- Modelo de telemetria/custo por etapa (local-first).