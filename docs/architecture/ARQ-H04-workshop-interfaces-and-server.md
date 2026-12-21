---
type: Architecture
id: ARQ-H04
title: "Workshop — interfaces do usuário, CLI e servidor local"
description: "Como o owner, os agentes e o CI usam o Workshop hoje (mix tasks) e por que o próximo passo é um binário CLI e um servidor local em socket, no lugar de misturar uso de dev com uso de produção."
rag_index: false
tags: [architecture, workshop, adlc, cli, server, ux]
related:
  - docs/INDEX.md
  - docs/status/ESTADO-ATUAL.md
  - docs/reference/workshop/README.md
  - projects/orchestrator/README.md
created: 2026-12-20T00:00:00Z
updated: 2026-12-20T00:00:00Z
---

# Workshop — interfaces do usuário, CLI e servidor local (proposta)

## 1. Problema

Hoje todo uso passa por `mix workshop.*`, rodando de `projects/orchestrator/`. Isso funciona
para desenvolver e testar, mas não é uma boa interface para o resto:

- Exige Elixir/Mix e o código fonte no diretório certo. Compila antes de rodar, então cada
  comando paga o custo de boot da BEAM.
- Cada comando cria uma BEAM nova. O `Orchestrator` e o `Tasks.Supervisor` vivem só enquanto
  aquele comando roda. O estado que sobra entre comandos é apenas o SQLite do `EventLog`.
- Não há servidor para vários clientes: outro terminal, um agente externo ou o CI não
  conseguem consultar `status`, `inbox` ou responder uma escalação de um processo vivo.
- A saída e o exit code são pensados para humano, não como contrato JSON estável.

## 2. Quem usa o quê

| Usuário | Precisa | Interface certa |
| --- | --- | --- |
| Owner, no repo | iniciar tarefa, ver status, responder escalação, registrar merge, ver métricas | CLI curta (`workshop ...`) com `--json` |
| Agente / worker (Orca, pi, codex) | submeter tarefa, consultar inbox, verificar receipt | CLI/JSON ou socket local |
| CI (GitHub Actions) | `setup --verify`, `docs`, `gate --evidence`, `metrics` | CLI com exit code fail-closed |
| Outro app / IDE / UI futura | status e eventos em tempo real | servidor local (socket; HTTP/MCP só se necessário) |

## 3. Opções

**A. Manter só `mix workshop.*`.**
Custo zero agora. Serve para dev. Não serve para uso diário nem CI, e prende a interface ao
projeto Mix.

**B. Binário único `workshop` (escript ou release).**
Um comando, sem Mix, com as mesmas operações de hoje em modo one-shot. Resolve
"não quero digitar mix" e o uso em CI. Continua sem estado vivo entre invocações.

**C. Servidor local `workshop serve` + CLI fina.**
Um daemon por usuário ou por repo, escutando num Unix domain socket com permissão `0600`.
Guarda `Orchestrator`, `Tasks.Supervisor`, `EventLog` e waiters vivos. A CLI fala com ele por
JSON. Se não existir servidor, a CLI pode subir um sob demanda ou rodar one-shot.
O `Workshop.Channel` já tem a semente disso: socket Unix, peer check, token, broker.

**D. Servidor HTTP/MCP público.**
Só faz sentido quando existir UI remota ou outro processo fora da máquina. Antes disso é
superfície de rede e autenticação sem demanda real.

## 4. Recomendação

Ordem B → C, mantendo A só para desenvolvimento:

1. **Fase 1 — CLI `workshop` (escript/release).** Embrulhar as funções que já existem em
   `lib/mix/tasks` num entrypoint único, com subcomandos iguais
   (`workshop agent`, `workshop orchestrate`, `workshop setup`, `workshop gate`,
   `workshop docs`, `workshop metrics`, `workshop answer`, `workshop channel`).
   Todo subcomando aceita `--json` e mantém o exit code atual (0 ok, 1 FAIL, 2 erro de uso).
   As mix tasks continuam chamando a mesma lógica.
2. **Fase 2 — daemon local.** `workshop serve` sobe o `Application` do Workshop e abre um
   Unix socket `~/Library/Application Support/hkit/workshop/workshop.sock` (modo `0600`,
   verificação de peer). Métodos pedidos: `submit`, `status`, `inbox`, `wait`, `cancel`,
   `answer`, `merge.recorded`, `metrics`, `ping`. Tokens de owner para mutações; agentes
   recebem token de dispatch com escopo e TTL, como no `Channel`.
3. **Fase 3 — cliente fino.** A CLI detecta o socket: usa o daemon quando está de pé;
   senão roda one-shot (ou sobe o daemon com `--start`). Nada muda no protocolo de eventos.

## 5. Regras que não mudam

- Servidor é local, do owner, escuta só em Unix socket `0600`. Sem porta de rede.
- O servidor nunca faz push e nunca faz auto-merge; `merge.recorded` só nasce do comando
  humano.
- Toda resposta é JSON e o exit code é fail-closed (0 só em PASS).
- Redação via `hkit-redact` antes de qualquer gravação; Bronze continua read-only.
- O estado durável continua no `EventLog` SQLite; o daemon é conveniência, não a fonte.

## 6. Próximas tarefas (propostas)

- T01 — extrair a lógica de cada `lib/mix/tasks/workshop.*.ex` para uma função pública testável
  (sem `Mix.raise`), deixando a mix task só como casca.
- T02 — criar o escript/release `workshop` com subcomandos, `--json` e exit codes; smoke test
  em `test/`.
- T03 — `workshop serve` sobre Unix socket com `ping` e `status`; teste de permissão `0600`
  e de peer.
- T04 — `submit`/`wait`/`answer` no socket com token de owner e teste de concorrência;
  CLI escolhe daemon ou one-shot.
