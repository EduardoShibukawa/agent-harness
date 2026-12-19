---
type: Report
id: STATUS-2026-12-19
title: "Estado atual do agent-harness — 2026-12-19"
description: "Mapa visual do que existe hoje no agent-harness: hkit, Workshop/ADLC, configs .harness por app, dogfood com Orca, verificação e pendências para a visão final."
rag_index: false
tags: [status, architecture, diagrams, adlc, v2, mermaid]
related:
  - docs/INDEX.md
  - ARCHITECTURE.md
  - VISION_AND_MVP.md
  - docs/reports/2026-12-19-docs-tools-research.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-19T00:00:00Z
---

# Estado atual do agent-harness — 2026-12-19

Este documento responde a três perguntas:

1. O que já existe e funciona hoje.
2. Como as peças se conectam.
3. O que falta para chegar à visão final.

Use os diagramas como mapa. O texto aponta os arquivos e comandos que provam cada parte.

## 1. Visão em uma frase

`hkit` é o piso determinístico (Rust, fail-closed, receipts). O Workshop/ADLC (Elixir) é o orquestrador e o agente que executa o ciclo de desenvolvimento. O repositório é um monorepo com configuração `.harness/` por app, verificado por dogfood com workers Orca e com o próprio orquestrador.

## 2. Arquitetura atual

```mermaid
flowchart TB
  subgraph Intent["Intenção e contrato"]
    Spec["Specs, tasks, ADRs"]
    Config[".harness/config.yaml + .harness/app/config.yaml"]
    IntentDoc["docs/intent.md"]
  end

  subgraph Workshop["Workshop / ADLC (Elixir)"]
    Policy["Workshop.Tasks.Policy (L1-L4)"]
    Orch["Workshop.Orchestrator (submit, status, inbox, wait_task)"]
    Agent["Workshop.Agent (tools, traces, learn)"]
    Goal["Workshop.Goal (--goal --verify)"]
  end

  subgraph External["Workers externos (opcional)"]
    Orca["Orca workers (OpenCode, modelos free)"]
  end

  subgraph Floor["hkit (Rust, piso determinístico)"]
    CLI["hkit-cli"]
    Core["hkit-core (Sans-IO)"]
    Receipts["receipts blake3"]
    Packs["packs/ (rust, python, typescript)"]
  end

  subgraph Apps["Apps do monorepo"]
    DataML["data-ml (Python)"]
    Orches["projects/orchestrator (Elixir)"]
    Crates["crates (Rust)"]
  end

  Spec --> Orch
  IntentDoc --> Config
  Config --> CLI
  Orch --> Agent
  Orch --> Orca
  Policy --> Orch
  Goal --> Orch
  Agent --> CLI
  Orca --> CLI
  Agent --> Goal
  CLI --> Core
  CLI --> Receipts
  CLI --> Packs
  CLI --> DataML
  CLI --> Orches
  CLI --> Crates
```

Leitura do diagrama:

- `hkit` não chama o Workshop. A dependência é de mão única: o Workshop chama `hkit` por CLI/JSON e lê receipts.
- Orca é uma camada opcional de paralelismo para abrir workers. O orquestrador interno também executa tarefas em paralelo.
- As configs `.harness/` definem o piso de segurança e as regras de verificação por app.

## 3. Ciclo ADLC atual

```mermaid
sequenceDiagram
  participant O as Owner
  participant S as Spec / Task
  participant Or as Workshop.Orchestrator
  participant W as Agent ou Worker
  participant H as hkit

  O->>S: intent, ACs, tasks
  S->>Or: submit(spec, workdir, model)
  Or->>W: task_id + workdir + prompt
  W->>H: editar código e rodar checks
  H-->>W: receipt / verify result
  alt PASS
    W-->>Or: task.completed + result
    Or-->>O: inbox_task + evidência
  else FAIL
    W-->>Or: task.failed ou escalação
    Or->>W: retry ou correção
  end
```

O que já está implementado nesse ciclo:

- `Workshop.Orchestrator`: `submit/2`, `status/2`, `inbox/2`, `inbox_task/3`, `wait_task/4`.
- Isolamento por `task_id` no inbox e workdirs separados.
- `Workshop.Agent`: ferramentas nativas de leitura, escrita, busca e edição; guardas; limite de passos; fallback final; trace por span.
- `Workshop.Goal`: loop com `--goal`, `--verify` e `--max-turns`, estado em `.storage/goal.json`.
- `Workshop.Tasks.Policy`: autonomia L1-L4 por risco e evidência medida.

## 4. Configuração do monorepo (SPEC-H72)

```mermaid
flowchart LR
  Root[".harness/config.yaml"] --> Resolve["resolver de config"]
  App[".harness/app/config.yaml"] --> Resolve
  Legacy["harness.yaml (fallback legado)"] -.-> Resolve
  Resolve --> Merged["config efetiva"]
  Merged --> Floor["protected_paths + contract.legacy (união)"]
  Merged --> Craft["profile, stacks, verify_rules do app"]
  Merged --> Doctor["hkit doctor / hkit verify"]
```

Regras atuais:

- A config raiz fica em `.harness/config.yaml`.
- Cada app pode ter `.harness/<app>/config.yaml`.
- O merge preserva o piso: `protected_paths` e `contract.legacy` são unidos.
- `hkit setup --layout legacy|dot-harness --app <rel>` escreve no layout escolhido.
- Configs já criadas: `.harness/data-ml/config.yaml` e `.harness/projects/orchestrator/config.yaml`.
- `hkit doctor` retorna `status ok` na raiz, em `data-ml` e em `projects/orchestrator`.

## 5. Portão de verificação fail-closed

```mermaid
flowchart TD
  Change["diff / worktree"] --> Verify["hkit verify --diff --ratchet --layer all"]
  Verify --> Contract["camada contract: docs, ACs, tasks, RED proof"]
  Verify --> Stack["camadas de stack: format, lint, tests"]
  Verify --> Layers["camadas ETL / UI / API"]
  Contract --> Gate{"todas passaram?"}
  Stack --> Gate
  Layers --> Gate
  Gate -->|sim| Receipt["receipt PASS + blake3"]
  Gate -->|não| Fail["exit 1/2 + last-fail.log + hints"]
```

Regras atuais:

- Finding de contrato tem `rule_id`, `message`, `path`, `line`, `hint`, `suggested_command` e `skipped`.
- `hkit verify --layer contract --json` emite os campos estruturados (SPEC-H70 T02).
- Finding não-skipped falha; skip de legado é informativo.
- O gate de contrato acusa `HG-AC-ORPHAN` quando um teste cita uma AC que a spec não declara. Specs/tasks novas precisam estar visíveis no `git ls-files` para o gate enxergar as declarações.

## 6. O que já está feito

| Área | Estado | Evidência |
| --- | --- | --- |
| Piso `hkit` | Dois crates Rust, CLI, hooks, receipts, Bronze read-only, redação, packs e camadas de verificação | `crates/hkit-core`, `crates/hkit-cli`, `AGENTS.md`, `ARCHITECTURE.md` |
| Config monorepo H72 | Raiz `.harness/config.yaml`, merge root+app, layout legacy/dot-harness, configs de app | `crates/hkit-cli/src/{config.rs,util.rs,setup.rs}`, `.harness/` |
| `hkit doctor` | `status ok` na raiz, `data-ml` e `projects/orchestrator` | execução local em 2026-12-19 |
| Agente Workshop | Ferramentas nativas, guardas contra restore/checkout/reset, recusa de truncamento, limite de passos, fallback, trace | `projects/orchestrator/lib/workshop/agent.ex` |
| LearN e trace | `workshop.agent.learn` com `ok`/`forced`/`error`; `workshop.agent.trace`; testes de learn | `agent_learn_test.exs` (5 testes), `agent_test.exs` |
| Goal loop H71 | `mix workshop.goal --goal --verify --max-turns`; estado em `.storage/goal.json`; testes do `Workshop.Goal` | `workshop.goal.ex`, `goal.ex`, `goal_test.exs` (6 testes) |
| Orquestrador | `wait_task`/`inbox_task` com filtro por task; tarefas paralelas; inbox durável | `workshop/orchestrator.ex`, dogfood em `.storage/orca/` |
| Política ADLC | Autonomia L1-L4 por risco e evidência; L4 hard off | `workshop/tasks/policy.ex` + testes (SPEC-H61 T02) |
| Hints H70 | `hint`, `line`, `suggested_command`; hint de `HG-AC-UNCOVERED`; tarefas T01/T02 | `hkit-core/src/contract.rs`, `contract_tests.rs` |
| JSON H70 T02 | `hkit verify --layer contract --json` com 7 campos estruturados; testes de CLI | `contract_json_tests.rs`, `crates/hkit-cli/src/contract.rs` |
| H69 | T01-T03 concluídas: `hkit graph` read-only, query, ciclos, diagnósticos (ciclos, unused, boundary), incremental com cache blake3, `--max-files` | `crates/hkit-cli/src/graph.rs`, `docs/tasks/SPEC-H69/` |
| Dogfood Orca | 9 workers concluíram tarefas em modelos free; `w7` fez o JSON, `w8` as tasks H69, `w9` o dogfood ADLC | relatórios em `.storage/orca/` |
| Dogfood ADLC | Duas tarefas isoladas pelo `Workshop.Orchestrator`; 16/16 checks; 2355 ms; policy L1-L4 conferida | `.storage/orca/adlc_dogfood_report.md` |

### Nuances importantes

- O modelo `nvidia/nemotron-3.5-lightning-30b-a3b` usado antes no dogfood passou a ser rejeitado pelo OpenRouter. O script de dogfood ADLC agora testa candidatos e usa `nvidia/nemotron-3.5-lightning`.
- O inbox do orquestrador é um stream durável compartilhado. O isolamento é provado por `task_id`; um script que assume stream vazio pode ver mensagens antigas.
- Corrida em `publish_inbox` corrigida: `EventLog.append_next/5` faz read+append em uma única transação GenServer (atômico); `publish_inbox` usa append_next; teste concorrente (`orchestrator_concurrency_test.exs`) valida retenção de todas as mensagens.
- Muitas mudanças desta sessão ainda não têm commit. O estado atual está no worktree.

## 7. O que está pendente para a visão final

Prioridade sugerida:

1. **Validar e fechar o estado atual**: revisar diffs, rodar `hkit verify` final, fazer commit quando o owner pedir.
2. **Implementar SPEC-H69**: concluído (T01-T03) — grafo multi-stack, consultas, ciclos e diagnósticos; pendem apenas T04+ (se houver) e stacks adicionais.
3. **Completar o ADLC (SPEC-H61)**: traces de decisão, promoção de autonomia por evidência, papel de docs no mesmo PR e loop de aprendizado.
4. **Fechar o runtime do agente (SPEC-H68)**: adapter para agentes externos (`pi`/`codex`) e evidência de evals.
5. **Fechar as specs V1 ainda draft**: H63 (observabilidade/métricas), H64 (CI/CD e auto-merge), H65 (risco/revisão e docs role), H66 (ACs, recipes e DoD).
6. **Pendências pontuais**: SPEC-H27 (spans Claude/AGY com evidência real), H59/H60 (harness adaptativo e evolução), H35 (A/B com runs reais), H36/E5.
7. **Endurecer o orquestrador**: corrida de `publish_inbox` corrigida e coberta por teste concorrente (concluído).
8. **Documentação nossa**: decidir o formato final usando a pesquisa em [docs/reports/2026-12-19-docs-tools-research.md](../reports/2026-12-19-docs-tools-research.md) e a spec de docs role (SPEC-H65).

## 8. Specs principais e status

| Spec | Tema | Status |
| --- | --- | --- |
| SPEC-H59 | Harness adaptativo por projeto | active |
| SPEC-H60 | Loop de evolução do projeto | active |
| SPEC-H61 | Fronteira orquestrador/ADLC | draft (parcial: policy L1-L4 + autonomy, decision traces + payload_hash, publish_inbox race corrigida com append_next atômico + teste concorrente) |
| SPEC-H62 | Runtime e ferramentas do Workshop | active |
| SPEC-H63 | Observabilidade, traces e métricas | draft |
| SPEC-H64 | CI/CD, auto-merge e setup | draft |
| SPEC-H65 | Risco, revisão, agentes e docs role | draft |
| SPEC-H66 | ACs, recipes e DoD | draft |
| SPEC-H67 | Canal de comunicação entre agentes | active |
| SPEC-H68 | Runtime do agente e compatibilidade ADLC | active |
| SPEC-H69 | Grafo multi-stack e diagnósticos | draft (T01-T03 concluídas: query, ciclos, diagnósticos, incremental) |
| SPEC-H70 | Hints de verificação e erros de compilador | draft (T01/T02 implementados) |
| SPEC-H71 | Goal loop do agente e gate de verificação | draft (T01-T03) |
| SPEC-H72 | Config `.harness` de monorepo | draft (T01-T03) |

## 9. Como verificar o estado

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -q
cd projects/orchestrator && mix format --check-formatted && mix test
hkit doctor --repo .
hkit doctor --repo data-ml
hkit doctor --repo projects/orchestrator
hkit verify --diff --ratchet --layer all --repo .
```

Dogfood do orquestrador:

```bash
cd projects/orchestrator
mix run ../../.storage/orca/adlc_dogfood.exs
```

O script sai com código 0 só quando os 16 checks passam.
