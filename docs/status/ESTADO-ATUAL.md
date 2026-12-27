---
type: Report
id: STATUS-2026-12-20
title: "Estado atual do agent-harness — 2026-12-20"
description: "Mapa visual do que existe hoje no agent-harness: hkit, Workshop/ADLC, configs .harness por app, dogfood com Orca, verificação e pendências para a visão final."
rag_index: false
tags: [status, architecture, diagrams, adlc, v2, mermaid]
related:
  - docs/INDEX.md
  - ARCHITECTURE.md
  - VISION_AND_MVP.md
  - docs/reports/2026-12-19-docs-tools-research.md
created: 2026-12-19T00:00:00Z
updated: 2026-12-20T00:00:00Z
---

# Estado atual do agent-harness — 2026-12-20

> **Atualização 2026-12-22 (auditoria):** este retrato é de 2026-12-20. Depois dele entraram no `main` o app `apps/cavaco` (SPEC-R1), as specs V2 (H73–H79, R1–R5) e a reorganização de specs/tasks em `docs/apps/<app>/`. O status de cada spec agora vive só no campo `delivery` do frontmatter (vocabulário do [truthful spec audit](../reports/2026-12-22-truthful-spec-audit.md)); a seção 8 e o `docs/INDEX.md` §3 são gerados dele. O `status: active` do frontmatter não quer dizer `verified`.

Este documento responde a quatro perguntas:

1. O que já existe e funciona hoje.
2. Como as peças se conectam.
3. Como usar o orquestrador, o agente e o ADLC.
4. O que falta para chegar à visão final.

Use os diagramas como mapa. O texto aponta os arquivos e comandos que provam cada parte.

## 1. Visão em uma frase

`hkit` é o piso determinístico (Rust, fail-closed, receipts). O Workshop/ADLC (Elixir) é o orquestrador e o agente que executa o ciclo de desenvolvimento. O repositório é um monorepo com configuração `.harness/` por app, verificado por dogfood com workers Orca e com o próprio orquestrador.

Pronto para uso local? Sim, para o MVP. O orquestrador executa tarefas isoladas, o agente roda com ferramentas e traces, e o ADLC cobre setup, gate, docs, métricas e demo (362 testes verdes no Workshop). O ciclo real completo intent → design → JUDGE → task → worker → verify → escalation → PR → merge humano foi concluído em 2026-12-21 (PR #59, merge `d5cc67c5`, `verified_change_rate=1.0`). Ainda não está pronto para produção: `workshop.setup --apply` só valida o hash e não aplica; auto-merge fica desligado; e faltam evidências reais de H27 e H35.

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
- O trabalho de ativação de H27/H64 e a atualização de status estão commitados (`1b47c674`, `197620ea`, `edf6f8d2`).

## 7. O que está pendente para a visão final

### Milestone atual

Estamos no fim do **MVP** (W0/W1), a caminho do **V1** (W2). O MVP pede: primeira fatia
vertical (SPEC-H62), observabilidade O1–O3, CI obrigatório (SPEC-H64 C1), piso de risco
(SPEC-H65 R1), receitas de AC/DoD (SPEC-H66 A1/A5) e **um ciclo real completo**
intent → design → JUDGE → task → worker → verify → escalation → PR → merge humano neste
repositório, com receipt, trace, resposta humana e merge gravados.

Já existe a fatia vertical (`mix workshop.demo`), traces, receipts, gate de DoD, porta de
risco, policy L1–L4 e dogfood do orquestrador. O ciclo real completo com merge humano foi
registrado (PR #59, merge `d5cc67c5`): `verified_change_rate=1.0`, `task_success_rate=1.0`,
`escalation_packet_completeness=1.0`. Os alvos de observabilidade ainda não foram atingidos
(`trace_coverage` = insufficient_data, `span_completeness` = 0.0, `lost_ack_events` = 0.18);
faltam spans reais com telemetria completa para sair de W1 e entrar em W2.

Para o **V1** (W2–W3): 30 primeiras tasks reais de intenção dentro dos alvos de V1
(`regret_free_merge_rate` ≥ 95% em 14 dias, `revert_rate` ≤ 2%, `task_success_rate` ≥ 70%,
`false_escalation_rate` ≤ 10%, fila ≤ 5, `spec_traceability` 100%, ≥ 30 sessões Gold com
telemetria), pilot de auto-merge low-risk L3 só depois de W2 + aprovação do owner, e
fechar as evidências reais de H27 e H35. Depois de V1 vem **V2/Vn**: melhorias aprendidas,
uma por versão, com hipótese, métrica, alvo e experimento A/B.

As interfaces de uso (CLI e servidor local) estão propostas em
[ARQ-H04](../architecture/ARQ-H04-workshop-interfaces-and-server.md).

Situação por spec: ver a seção 8 (gerada do frontmatter `delivery`).

Prioridade sugerida:

1. **Evidência real de SPEC-H27 (E10/E11)**: ativa, mas a captura de spans com uma sessão Claude real e o par AGY ao vivo ainda estão "a confirmar". Precisa de um runner/transcript real.
2. **SPEC-H35 T04**: `blocked`. AC-4 exige runs A/B reais financiados (`n >= 10` x 2 modelos x 4 braços, depois `n >= 6` slices pareados no Orca). É a única AC que impede a spec de sair de `draft`.
3. **SPEC-H58 T03**: `blocked`. A revisão cruzada precisa de um segundo modelo; a revisão de 2026-12-11 foi de modelo único.
4. **Fechar o ADLC (SPEC-H61)**: o MVP funciona; faltam `workshop.setup --apply` real (hoje é guardado e só valida o hash), auto-merge guiado por evidência e evidências reais de H64 (CI no GitHub).
5. **Runtime do agente (SPEC-H68)**: adapter externo `pi`/`codex` existe; falta evidência de evals com runs reais.
6. **Endurecer o orquestrador**: corrida de `publish_inbox` corrigida e coberta por teste concorrente (concluído).
7. **Documentação nossa**: decidir o formato final usando a pesquisa em [docs/reports/2026-12-19-docs-tools-research.md](../reports/2026-12-19-docs-tools-research.md) e a spec de docs role (SPEC-H65).

## 8. Specs principais e status

Contagem gerada a partir do campo `delivery` no frontmatter de cada spec (a única fonte de status). A lista completa, spec por spec, está em [docs/INDEX.md §3](../INDEX.md).

<!-- spec-status:begin (generated by `mise run spec-status:write` from the spec frontmatter; edit the spec, not this block) -->
| Delivery | Specs | IDs |
| --- | --- | --- |
| `draft` | 5 | H05, R2, R3, R4, R5 |
| `stub` | 4 | H73, H74, H77, H78 |
| `partial` | 13 | H35, H58, H60, H61, H63, H64, H66, H71, H75, H76, H79, H80, H81 |
| `implemented-unverified` | 65 | H01, H02, H03, H04, H06, H07, H08, H09, H10, H11, H12, H13, H14, H15, H16, H17, H18, H19, H20, H21, H22, H23, H24, H25, H26, H27, H28, H29, H30, H31, H32-filter, H33, H34, H36, H37, H38, H39, H40, H41, H42, H43, H43-FIXTURES, H44, H45, H46, H47, H48, H49, H50, H51, H52, H53, H54, H55, H56, H57, H59, H62, H65, H67, H68, H69, H70, H72, R1 |
| `verified` | 0 | - |
<!-- spec-status:end -->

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

## 10. Como usar o orquestrador, o agente e o ADLC

Comandos rodados de `projects/orchestrator/`. O detalhe completo está no [README do orquestrador](../../projects/orchestrator/README.md).

### Orquestrador

```bash
mix workshop.orchestrate --prompt "Crie hello.txt" --workdir /tmp/w --model openai/gpt-4o-mini
```

API Elixir (exemplo completo em `.storage/orca/adlc_dogfood.exs`):

```elixir
{:ok, _} = Application.ensure_all_started(:workshop)
{:ok, orch} = Workshop.Orchestrator.start_link(event_log: Workshop.State.EventLog)
id = Workshop.Orchestrator.submit(%{prompt: "...", workdir: wd, model: model}, orch)
msgs = Workshop.Orchestrator.wait_task(id, 0, 120_000, orch)
```

Funções: `submit/2`, `status/2`, `inbox/2`, `inbox_task/3`, `wait_task/4`, `resume/1`.
Cada tarefa tem workdir próprio e isolamento por `task_id` no inbox durável.

### Agente

```bash
mix workshop.agent --workdir PATH --prompt "..." --model openai/gpt-4o-mini
mix workshop.agent --workdir PATH --agent external --command pi --prompt "..."
mix workshop.chat --workdir PATH --model openai/gpt-4o-mini
mix workshop.goal --goal "..." --workdir PATH --verify "mix test" --max-turns 5
mix workshop.agent.trace --path PATH/.traces/agent_<id>.json
mix workshop.agent.learn --workdir PATH
```

O agente usa API compatível com OpenAI (`OPENAI_API_KEY` ou keychain `openrouter_api_key`,
base padrão `https://openrouter.ai/api/v1`, mude com `OPENAI_API_BASE`).
Cada execução grava um trace em `.traces/` e um registro em `.storage/agent_runs.jsonl`.

### ADLC

```bash
mix workshop.setup --dry-run                  # plano e hash do setup
mix workshop.setup --verify <plan_hash>       # checa drift
mix workshop.demo --fixture PATH              # fatia vertical completa, sem chamar modelo
mix workshop.answer <id> resume --actor owner # resposta humana a escalação
mix workshop.answer --merged <sha> --task-id <id> --actor owner
mix workshop.gate --evidence evidence.json    # gate DoD fail-closed
mix workshop.docs --files docs/INDEX.md --repo ../.. --json
mix workshop.metrics --json --db .storage/orchestrator/state.db --trace-dir .storage/orchestrator/traces
mix workshop.channel serve|mint|install-launchd
```

O workshop nunca faz push e nunca faz auto-merge. `workshop.setup --apply --confirm <hash>`
valida o hash e para; o apply real não está implementado no MVP.
