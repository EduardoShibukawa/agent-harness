---
type: Report
id: AUDIT-2026-12-22
title: "Auditoria do repositório — agent-harness — 2026-12-22"
description: "Notas de 0 a 10 para arquitetura, código, testes, visão, docs e prontidão para agentes de IA, com critérios, evidências, motivo e sugestões priorizadas. Primeira rodada da série de auditorias."
rag_index: false
tags: [audit, scores, docs, tests, architecture]
related:
  - docs/reports/2026-12-21-flow-audit.md
  - docs/reports/2026-12-22-truthful-spec-audit.md
created: 2026-12-22T00:00:00Z
audit:
  rubric_version: 1
  repo: EduardoShibukawa/agent-harness
  sha_start: cc1e74cad41b731d8e03b294b3b961b9e1224d4a
  sha_audited: 7e5721a5161049ca20d3eb7db2357a58ab13129e
  sha_final_check: 7e5721a5161049ca20d3eb7db2357a58ab13129e
  scores:
    arquitetura: 7
    codigo: 8
    testes: 7
    visao: 6
    docs: 5
    ai_readiness: 8
---

# Auditoria do repositório — agent-harness — 2026-12-22

Auditoria feita na nuvem, a partir do GitHub, sem acesso ao Mac do owner. As notas
valem para o commit auditado. As correções de docs que este PR traz estão na seção 9
e não mudam as notas (a próxima rodada reavalia).

## 1. Commits auditados

| Campo | Valor |
| --- | --- |
| SHA inicial | `cc1e74c` (merge do PR #60, 2026-12-20) |
| SHA auditado | `7e5721a` (merge do PR #61, 2026-12-22 08:57 -03) |
| SHA da checagem final | `7e5721a` (nenhum commit novo no `main` até o fechamento) |

O `main` avançou durante a auditoria: o PR #61 entrou com 855 arquivos mudados
(app `apps/cavaco`, specs/tasks movidas para `docs/apps/<app>/`, specs V2 H73–H79 e
R1–R5, gate de baseline H75, remoção de `projects/orchestrator/target/`). Tudo foi
relido e os testes foram rodados de novo no `7e5721a`. Achados do `cc1e74c` que o
PR #61 resolveu estão marcados como resolvidos na seção 8.

## 2. Notas

| Dimensão | Nota | Resumo |
| --- | --- | --- |
| Arquitetura | **7** | Princípios fortes e registrados (ADRs H01–H12, 2 crates, Sans-IO), mas o core faz I/O de arquivo e o mapa estava atrás da árvore. |
| Código | **8** | fmt, clippy `-D warnings` e ruff limpos; lints negam `unwrap`/`expect`/`panic`; arquivos de teste estouram o teto de 750 linhas. |
| Testes | **7** | Volume e profundidade altos; um teste Rust falha sob paralelismo; CI não bloqueia merge. |
| Visão | **6** | Metas e marcos claros, mas várias fontes de status se contradizem e o V2 começou antes de fechar o V1. |
| Docs | **5** | Índice e entrada boas; 116 de 766 links relativos quebrados (15%) e vários docs atrás do código. |
| AI quality/readiness | **8** | `AGENTS.md` curto, skills, hooks e gates que dão feedback; ambiente completo difícil de montar e status contraditórios. |

## 3. Método e rubrica (versão 1)

Cada dimensão tem 5 critérios de 0 a 2 pontos (0 = ausente ou violado, 1 = parcial,
2 = atende). A nota é a soma. A mesma rubrica vale para todos os repos, para comparar
rodadas e repos.

| Dimensão | Critérios |
| --- | --- |
| Arquitetura | A1 fronteiras documentadas; A2 código respeita as fronteiras; A3 modularidade e acoplamento; A4 mapa bate com a árvore; A5 decisões registradas e reversíveis |
| Código | C1 format/lint limpos; C2 disciplina de erro e segurança; C3 orçamento de tamanho respeitado; C4 higiene (sem órfãos/artefatos); C5 consistência |
| Testes | T1 volume e cobertura de stacks; T2 suíte verde numa máquina limpa; T3 determinismo e isolamento; T4 gates no CI e bloqueio de merge; T5 profundidade (negativos, property, mutação) |
| Visão | V1 norte e métricas; V2 marcos com critério de saída; V3 fonte única sem contradição; V4 status honesto vs visão; V5 foco e estabilidade |
| Docs | D1 índice/entrada; D2 links e caminhos resolvem; D3 docs batem com o código; D4 onboarding humano; D5 volume e navegação |
| AI readiness | R1 instruções de agente na raiz, curtas; R2 build/test claros e rodáveis num ambiente genérico; R3 guardrails automáticos com feedback; R4 skills/templates/specs para agentes; R5 custo de contexto e veracidade dos docs para agentes |

### Comandos rodados no `7e5721a` (Linux, nuvem)

| Comando | Resultado |
| --- | --- |
| `cargo fmt --all -- --check` | ok |
| `cargo clippy --workspace --all-targets -- -D warnings` | ok |
| `cargo test --workspace -q --no-fail-fast` | 884 passaram, **1 falhou** (`hook_state::tests::stop_cap_clean_tree_scoped_allows_without_receipt`) |
| `cargo test -p hkit-cli --bin hkit -- --test-threads=1` (no `cc1e74c`) | 510/510 passaram: a falha some em série |
| `cd data-ml && uv run ruff format --check . && uv run ruff check .` | ok |
| `cd data-ml && uv run pytest -q` | 537 passaram, 2 pulados (macOS-only) |
| `uv run pytest -q` (raiz, `harness/tests`) | 244 passaram |
| `bun test adapters/` | 68 passaram |
| `bun test harness/agent-catalogs/catalog.test.js` | 11 passaram |
| `bun test fixtures/kinetix/tests/` | 7 passaram |
| link check de todos os `.md` (script da auditoria) | 766 links relativos, 116 quebrados |

**Não rodado:** `mix test` do `projects/orchestrator` (415 `test "` estáticos) e do
`apps/cavaco` (63), porque o ambiente não tem Erlang 29 / Elixir 1.20; `mise run
ci-gate`, `hkit doctor` e `hkit verify` (dependem de `.storage/`, `mise` e do binário
instalado); a suíte macOS de sandbox (Seatbelt). No GitHub, o check `Workshop` do
`7e5721a` terminou em **failure** e o `Test (test-all)` ainda não tinha conclusão.

## 4. Arquitetura — 7/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| A1 fronteiras documentadas | 2 | `ARCHITECTURE.md` §3 (DAG) e §4 (regras); ADRs H01–H12 em `docs/adr/`; ADR-H09 (vertical slices). |
| A2 código respeita fronteiras | 1 | `ARCHITECTURE.md:161` diz que o `hkit-core` "performs zero filesystem, network, or subprocess I/O", mas `crates/hkit-core/src/hooks.rs:48-58` (`append_hook_event` cria pasta e faz append em `.storage/harness/hook_events.jsonl`) e `crates/hkit-core/src/otel.rs:215-240` e `:274` (exporter OTLP grava e lê arquivo) fazem I/O fora de `#[cfg(test)]`. |
| A3 modularidade e acoplamento | 1 | 2 crates como prometido (`Cargo.toml`). Porém `projects/orchestrator/Cargo.toml:3-5` declara um workspace com membro `crates/hkit-core`, que não existe dentro de `projects/orchestrator/`, e o `Cargo.lock` ao lado é órfão. Três nomes de app Elixir em transição (workshop, orchestrator, cavaco; baixo planejado). |
| A4 mapa bate com a árvore | 1 | No `7e5721a`, `ARCHITECTURE.md` não citava `apps/cavaco/` nem `docs/apps/`, dizia `ADR-H01..H04` e chamava a raiz de `~/orca/agent-harness`. Corrigido neste PR (seção 9). |
| A5 decisões registradas | 2 | ADRs com status, specs com ACs, relatórios datados; renames em specs separadas (R1–R5). |

**Por que 7:** o desenho é bom e bem registrado; o que tira ponto é o core violar a
própria regra Sans-IO e restos de estrutura (Cargo órfão).

**Sugestões (prioridade):**

1. **Tirar o I/O do `hkit-core`** (`hooks.rs:48-58`, `otel.rs:215-240`, `:274`). Motivo: a regra Sans-IO é invariante (AGENTS.md, ARCHITECTURE.md §4) e o core é a parte "pura" que os testes de determinismo assumem. Por quê: I/O escondido no core torna o comportamento dependente do disco e quebra a promessa do ADR-H01. Onde: mover a escrita para `crates/hkit-cli/src/hook_emit.rs` e o exporter para o CLI; o core devolve só o `HookEvent` serializado e os spans.
2. **Apagar `projects/orchestrator/Cargo.toml` e `Cargo.lock`**. Motivo: workspace órfão que aponta para um caminho inexistente. Por quê: confunde ferramentas e agentes (`cargo` rodado nessa pasta falha) e contradiz "strictly 2 Rust crates". Onde: os dois arquivos; o `.gitignore` já ignora `projects/orchestrator/target/`.
3. **Fechar a nomenclatura antes de novas fatias** (R1 feito; R2/R3 pendentes). Motivo: hoje convivem `workshop`, `orchestrator`, `agent`, `cavaco` e `hkit`/`barulho`. Por quê: cada nome duplicado custa contexto e gera links quebrados (a reorganização de docs causou a maior parte dos 116). Onde: `VISION_AND_MVP.md` (tabela R1–R5).

## 5. Código — 8/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| C1 format/lint limpos | 2 | fmt, clippy `-D warnings`, `ruff format --check` e `ruff check` passam (seção 3). |
| C2 erro e segurança | 2 | `Cargo.toml:10-16`: `unsafe_code = "forbid"`, `unwrap_used`/`expect_used`/`panic = "deny"`; grep sem `unwrap`/`expect`/`panic!` no código de produção do core. Ressalva: `hooks.rs:50-57` engole erros com `let _ =` (evento perdido sem aviso). |
| C3 orçamento de tamanho | 1 | Código de produção dentro de 750 linhas, mas 8 arquivos de teste passam do teto que `AGENTS.md:28` aplica a "`<= 750L`/file": `hook_tests.rs` 1997, `hook_state_tests.rs` 970, `config_tests.rs` 919, `verify_tests.rs` 907, `loop_guard_state_tests.rs` 868, `verify_rules_tests.rs` 854, `main_tests.rs` 782, `stop_quality_tests.rs` 761 (todos em `crates/hkit-cli/src/`). |
| C4 higiene | 1 | Resolvido no PR #61: 296 artefatos de build em `projects/orchestrator/target/` (43 MB, inclusive `.dylib` de macOS) e o stub `projects/orchestrator/risk.ex`. Restam o Cargo órfão (A3) e caminhos de máquina em `.harness/config.yaml:19-20` (`/Users/shibuka/...`), contra a convenção B4 de `CONVENTIONS.md`. |
| C5 consistência | 2 | Convenções escritas e seguidas (`CONVENTIONS.md`), módulos por fatia, nomes estáveis no Rust e Python. |

**Por que 8:** a base é disciplinada e os gates passam; perde ponto por tamanho de
arquivos de teste e restos de higiene.

**Sugestões:**

1. **Decidir o teto para arquivos de teste**: dividir os 8 arquivos por fatia ou escrever no invariante que `*_tests.rs` tem outro teto. Motivo: hoje a regra escrita e o código divergem. Por quê: o slop ratchet e os agentes leem a regra literal; um arquivo de 1997 linhas custa contexto toda vez que um agente mexe em hooks. Onde: `crates/hkit-cli/src/hook_tests.rs` primeiro; `AGENTS.md:28` e `.harness/config.yaml` (`slop_budget`).
2. **Tirar os caminhos `/Users/shibuka/...` de `protected_paths`** e ler de variável ou de config do usuário. Motivo: viola a convenção B4. Por quê: no CI e em outra máquina a proteção do Bronze aponta para nada. Onde: `.harness/config.yaml:19-20`.
3. **Registrar falha de append em vez de `let _ =`** em `append_hook_event`. Motivo: telemetria perdida em silêncio. Por quê: as métricas de V1 (`trace_coverage`, `lost_ack_events`) dependem desses eventos. Onde: `crates/hkit-core/src/hooks.rs:50-57` (junto com a sugestão A1 de mover para o CLI).
4. **Limpar config morta**: `self_improvement.loop` (`.harness/config.yaml:112-116`) descreve um daemon que `AGENTS.md` diz estar aposentado; a descrição de `self-improve-once` em `mise.toml:173` ainda cita `harness.yaml`. Por quê: agentes tomam config como verdade.

## 6. Testes — 7/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| T1 volume e stacks | 2 | 898 `#[test]` em Rust, 781 testes Python rodados, 86 bun, 478 `test "` em Elixir (estático). |
| T2 verde numa máquina limpa | 1 | Rust 884/885; Python e bun verdes; Elixir não roda sem Erlang 29/Elixir 1.20 via `mise`. |
| T3 determinismo e isolamento | 1 | `stop_cap_clean_tree_scoped_allows_without_receipt` (`crates/hkit-cli/src/hook_state_tests.rs:128`) falhou em todas as 6 rodadas paralelas (5 no `cc1e74c`, 1 no `7e5721a`) (`left: Deny, right: Allow`) e passou sozinho e com `--test-threads=1`. Testes mudam variáveis do processo inteiro em paralelo, por exemplo `crates/hkit-cli/src/curate_tests.rs:16` (`set_var("PATH", "/usr/bin:/bin")`) e `output.rs:317`. A causa exata não foi isolada. |
| T4 CI bloqueia merge | 1 | `.github/workflows/ci.yml` tem 6 jobs, mas `ci.yml:1` diz que não há branch protection. O PR #60 entrou com o check `Verify` em failure (commit `a37d4aa`), e o `7e5721a` está com `Workshop` em failure. |
| T5 profundidade | 2 | Suítes negativas (`bronze_must_deny.rs`, `bronze_negative.rs`), replay (`test_bronze_replay.py`), mutação tier-3 (`.cargo/mutants.toml`), hidden suites de eval. |

**Por que 7:** muita cobertura e boa profundidade; perde por um teste instável e porque
o CI vermelho não impede merge.

**Sugestões:**

1. **Exigir os checks antes do merge**. Motivo: dois merges recentes com check vermelho. Por quê: o fail-closed do projeto termina no merge humano; sem bloqueio, o gate é só conselho. Onde: o comentário em `ci.yml:1` fala em plano GitHub Free, mas o repo é público, e repositório público no plano Free aceita branch protection e rulesets. Ativar em Settings > Rules exigindo `Lint`, `Test`, `Verify`, `Workshop` e `Secret Scan` (ação do owner).
2. **Isolar os testes que mudam o ambiente do processo**. Motivo: falha reproduzível sob paralelismo. Por quê: um vermelho intermitente ensina agentes e humanos a ignorar vermelho, e um agente pode "consertar" a lógica errada. Onde: `crates/hkit-cli/src/curate_tests.rs:16-25,43-47,76-85` e `output.rs:249-331`; passar o `PATH` como parâmetro ou serializar esses testes com um mutex comum; depois investigar `stop_cap_clean_tree_scoped_allows_without_receipt`.
3. **Ter um caminho de teste sem Elixir** documentado (`mise run test-rust-py-bun`, por exemplo) e um container ou devcontainer com o `mise` pronto. Por quê: hoje um agente na nuvem não consegue rodar `test-all` (seção 3).

## 7. Visão — 6/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| V1 norte e métricas | 2 | `docs/intent.md`; `VISION_AND_MVP.md` (tabela de marcos) e SPEC-H63 (dicionário de métricas, metas W0–W4). |
| V2 marcos com saída | 2 | MVP, V1 e V2 com critérios de saída e guardrails (`VISION_AND_MVP.md`, tabela "Program Milestones"). |
| V3 fonte única | 0 | O status vive em pelo menos cinco lugares que se contradizem: frontmatter das specs (`status: active` em 65 de 77 specs em `docs/apps/`), `docs/INDEX.md` (faltavam H67–H72 e H79), `docs/status/ESTADO-ATUAL.md` ("todas active, menos H35"), `docs/reports/2026-12-22-truthful-spec-audit.md` (nenhuma `verified`; H73/H74/H77/H78 "stub") e `VISION_AND_MVP.md` (R1 "In progress" com o app já no `main`). O próprio truthful audit abre dizendo que três relatórios de 2026-12-22 "contradict each other and the code". |
| V4 status honesto | 1 | O truthful audit é honesto e define o vocabulário `draft / implemented-unverified / verified`, mas não chegou ao INDEX, ao ESTADO-ATUAL nem ao frontmatter. |
| V5 foco | 1 | V1 não fechou (ESTADO-ATUAL §7: `trace_coverage` insufficient_data, `span_completeness` 0.0) e o V2 já abriu sete specs mais cinco renames (R1–R5). |

**Por que 6:** a visão é clara e ambiciosa; o problema é saber, num dado dia, o que é
verdade.

**Sugestões:**

1. **Uma fonte de status, gerada**: o frontmatter de cada spec com o vocabulário do truthful audit, e o INDEX/ESTADO gerados a partir dele por um comando. Motivo: cinco fontes divergentes. Por quê: agentes e o owner decidem pelo status; status errado gera trabalho duplicado ou merge de stub. Onde: `docs/apps/*/specs/*.md` (frontmatter), `docs/INDEX.md` §3, `docs/status/ESTADO-ATUAL.md` §8.
2. **Fechar o critério de saída do V1 antes de mais renames**. Motivo: métricas de V1 ainda sem dado. Por quê: rename amplo (R3 cita 805 arquivos com `hkit`) mexe em tudo e esconde regressões. Onde: `VISION_AND_MVP.md` (ordem R1→R5).

## 8. Docs — 5/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| D1 índice/entrada | 2 | `AGENTS.md` → `docs/INDEX.md`; README com quick start. |
| D2 links resolvem | 0 | 116 de 766 links relativos quebrados (15%), quase todos `specs/SPEC-*.md` que foram para `docs/apps/<app>/specs/`. 30 arquivos afetados; os piores: SPEC-H66 (9), SPEC-H61 (9), SPEC-H65 (8), ARQ-H03 (8), ADR-H10 (7). |
| D3 docs batem com o código | 1 | INDEX sem H67–H72/H79 e com uma linha em branco que quebrava a tabela; `ARCHITECTURE.md` sem `apps/cavaco`; README dizia "no shell scripts" com `install.sh` e `scripts/agent.sh` no repo; ESTADO-ATUAL com a seção 10 antes da 8 e a frase "edições de docs ficam no worktree". |
| D4 onboarding | 1 | Quick start bom; mas o exemplo completo do orquestrador aponta para `.storage/orca/adlc_dogfood.exs` (`docs/status/ESTADO-ATUAL.md:270`, `projects/orchestrator/README.md:35`), e `.storage/` não é versionado. `data-ml/` e `adapters/` sem README (já apontado no flow audit de 2026-12-21). |
| D5 volume e navegação | 1 | 507 arquivos em `docs/`, 310 deles tasks; a tabela de specs do INDEX tem mais de 70 linhas densas. Um relatório tem data futura no nome (`2026-12-23-overnight.md`, commitado em 2026-12-22 07:43 -03). |

**Por que 5:** a estrutura é boa, mas um em cada sete links quebrados e vários
mapas atrasados fazem o leitor (humano ou agente) cair em caminho errado.

**Sugestões:**

1. **Link check no gate de docs**. Motivo: a reorganização H79 quebrou 116 links sem nenhum gate perceber. Por quê: é barato e determinístico, bem no espírito do projeto. Onde: `hkit verify --layer contract` ou um job no `ci.yml`.
2. **Versionar o exemplo do dogfood** (`adlc_dogfood.exs`) fora de `.storage/`, por exemplo em `projects/orchestrator/eval/`. Por quê: o doc ensina um comando que ninguém mais consegue rodar.
3. **READMEs curtos de `data-ml/` e `adapters/`** com mapa de módulos e como rodar. Por quê: são dois apps sem entrada própria.

## 9. AI quality/readiness — 8/10

| Critério | Pontos | Evidência |
| --- | --- | --- |
| R1 instruções na raiz | 2 | `AGENTS.md` (48 linhas, teto de 80) e `CLAUDE.md` = `@AGENTS.md`; `apps/cavaco/AGENTS.md` e `projects/orchestrator/AGENTS.md`. |
| R2 build/test rodáveis | 1 | Comandos claros em `AGENTS.md` ("Verification Commands"), mas `mise run test-all` precisa de Erlang 29, Elixir 1.20, node 26 e bun pinados em `mise.toml`; numa nuvem genérica só deu para rodar Rust, Python e bun. |
| R3 guardrails automáticos | 2 | Hooks pre/post/stop, `hkit verify` fail-closed com hints, receipts `blake3`, lints que negam `unwrap`, ratchet de slop. |
| R4 skills e templates | 2 | 8 skills (`skills/`), `templates/worker_brief.md` (Design Gate), specs com ACs e tasks por app. |
| R5 contexto e veracidade | 1 | O mapa do `AGENTS.md` estava parcialmente atrás (lista de 12 schemas com 23 no repo, sem `docs/apps/`), e os status contraditórios (V3) fazem um agente acreditar que specs "active" estão prontas. |

**Por que 8:** é o ponto mais forte do repo, porque o próprio projeto é um harness
para agentes. Perde por ambiente difícil de montar e por status que enganam.

**Sugestões:**

1. **Status verdadeiro no frontmatter** (mesma sugestão de Visão 1). Por quê: é o que o agente lê primeiro ao abrir uma spec.
2. **Devcontainer ou imagem com o `mise` resolvido**. Por quê: agentes na nuvem (como esta auditoria) não conseguem rodar a suíte Elixir, e testes que não rodam viram suposição.
3. **Manter o `AGENTS.md` como mapa com ponteiros, não listas**: trocar enumerações longas (módulos do core e do CLI, schemas) por "ver `ls`" ou por um arquivo gerado. Por quê: listas manuais ficam velhas a cada PR; neste PR a lista de schemas já foi trocada.

## 10. Correções de docs feitas neste PR

| Arquivo | Mudança | Motivo |
| --- | --- | --- |
| 30 arquivos `.md` (ADRs, ARQs, specs, INTENT-V2, vision, reports) | 115 links relativos reapontados para `docs/apps/<app>/...` e outros caminhos atuais | Os alvos mudaram de pasta no PR #61; cada link foi reapontado só quando o nome do arquivo existia em um único lugar do repo. Sobra 1 link para `harness/diagnose.py`, que foi aposentado de propósito (SPEC-H02 cita o histórico). |
| `docs/INDEX.md` | Linhas de SPEC-H67, H68, H69, H70, H71, H72 e H79 na tabela §3, com o status do truthful audit; tirada a linha em branco que separava H73–R5 da tabela | As specs existiam e não estavam no índice; a linha em branco fazia as linhas H73–R5 saírem da tabela no Markdown. |
| `VISION_AND_MVP.md` | R1 (cavaco) de "In progress (another worker)" para "Rename merged to main in PR #61 (`2e4a74d`); spec status still draft", com o caminho novo | O app `apps/cavaco` já está no `main`. O status da spec não foi mudado (decisão do owner). |
| `ARCHITECTURE.md` | Título sem caminho de máquina; `docs/adr` H01..H12; `docs/apps`, `architecture`, `vision`, `status`; `apps/cavaco/` e a dependência por path do orchestrator | A árvore real (`projects/orchestrator/mix.exs:27` depende de `../../apps/cavaco`). |
| `AGENTS.md` | Lista de schemas vira contagem + exemplos (23 arquivos); entrada do INDEX cita `docs/apps/<app>/{specs,tasks}` | A lista tinha 12 de 23 schemas. Continua com 48 linhas. |
| `README.md` | Adapters incluem Codex; layout inclui `apps/cavaco/` e `docs/apps/`; frase "There are no shell scripts" corrigida | `adapters/codex_hooks.json`, `install.sh` e `scripts/agent.sh` existem; tasks do `mise` usam `cd`/`mkdir`/`cp`. |
| `docs/status/ESTADO-ATUAL.md` | Nota de atualização no topo (o que entrou depois de 2026-12-20 e ponteiro para o truthful audit); seção 10 movida para depois da 9; frase sobre "edições no worktree" removida | Ordem 6, 7, 10, 8, 9 confundia; a frase descrevia um estado local de outro dia. |

Nenhum arquivo de código, teste ou config foi alterado.

## 11. Para a rodada incremental (diária)

1. Registrar o SHA auditado (frontmatter `audit.sha_audited`) e, na próxima rodada, só rodar se `git rev-list <sha>..origin/main` não estiver vazio.
2. Ler `git diff --stat <sha>..origin/main` e reavaliar só os critérios tocados: crates → A2/C1–C4/T*; `docs/` → D*/V*; `AGENTS.md`, `skills/`, `mise.toml` → R*.
3. Rodar de novo os mesmos comandos da seção 3 (copiar a tabela) e o link check; comparar contagens (testes, links quebrados, arquivos acima de 750 linhas, checks do CI do SHA).
4. Manter `rubric_version: 1`; se a rubrica mudar, subir a versão e não comparar notas entre versões.
5. Escrever um novo `docs/reports/AAAA-MM-DD-repo-audit.md` com uma tabela "nota anterior → nota nova" e o motivo de cada mudança.
6. Pendências para conferir na próxima rodada: falha paralela de `stop_cap_clean_tree_scoped_allows_without_receipt`; check `Workshop` vermelho no `7e5721a`; `projects/orchestrator/Cargo.toml` órfão; I/O no `hkit-core`.

## 12. O que não foi verificado

- Suítes Elixir (`projects/orchestrator`, `apps/cavaco`): sem Erlang 29 / Elixir 1.20 no ambiente.
- `hkit doctor`, `hkit verify`, `mise run ci-gate` e o dogfood ADLC: dependem de `mise`, `.storage/` e de chaves locais.
- Suíte Seatbelt (`sandbox-real`) e testes marcados macOS-only (2 em `data-ml`).
- Comportamento real de modelos e evals (H27, H35, H68): fora do escopo de uma auditoria estática.
- Cobertura de linhas: o repo não tem ferramenta de cobertura configurada (`cargo-llvm-cov`, `pytest-cov`, `excoveralls` não aparecem), então T1 usa contagem de testes, não cobertura.
