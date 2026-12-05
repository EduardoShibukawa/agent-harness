# Gauntlet — MVP-1 Especificação Técnica

> Status: **MVP-1 completo no escopo declarado**. Store/Verifier/loop/status/report, Builder/fix via comando, checagem de escopo, custo injetado e integração opcional ao `hkit verify` são reais — veja §10 para o que é "real" vs. "limitado".

## 1. Objetivo e Não-Objetivos

**Objetivo:** provar o valor do loop `build -> verify -> fix` contra um agente único em tarefas pequenas, com gates determinísticos e parada explícita.

**Não objetivos (MVP-1):**
- Orquestração multiagente real (apenas 1 Builder; sem Planner/Reviewers/Judge separados).
- Auto-merge, escrita em Bronze, ou integração profunda com hkit (apenas ponto de chamada declarado).
- Julgamento por LLM, best-of-N, lanes paralelas, worktrees/sandbox (MVP-3).
- Modificar `hkit-core`, `hkit-cli`, `data-ml` ou `schemas/` do hkit.

## 2. Stack (justificativa)

Python `>=3.11` com `uv`/`hatchling`. O monorepo já padroniza Python + `uv` + `ruff` + `pytest` nos CLIs de `data-ml`, então iteração e os gates de qualidade são os mais baratos; compor o hkit é um `subprocess` na borda, sem ciclo de compilação Rust e sem duplicar toolchain TypeScript. Dependências: apenas `pyyaml` (config); núcleo de decisão é 100% stdlib e Sans-IO.

## 3. Fluxo do loop

```text
carregar gauntlet.yaml (fail-closed)
  -> congelar task.md + escopo
  -> rodada 1..max_rounds:
       Builder aplica mudanças (builder.command; fix_command nas próximas rodadas)
       -> captura diff REAL via git -> changes.patch + files tocados
       -> checa escopo (scope.paths/max_files) -> violation -> ESCALATE com evidência
       -> Verifier executa verify.commands (+ hkit_command se hkit_verify: true)
       -> escreve verify.json (redacionado) com builder/scope opcionais
       -> decide(): PASS | FIX | ESCALATE | STOP (real, puro)
       -> PASS/ESCALATE/STOP encerra; FIX realimenta o Builder via
          $GAUNTLET_FEEDBACK (checks falhos + excerpt redacionado)
  -> escreve decision.json + summary.md (custo injetado reportado)
```

`decide()` permanece a única fonte de decisão (pura). Sem `builder.command`, o loop mantém um stub explícito e documentado (`changes.patch` com comentário) — útil para testar o harness sem um agente real. Custo é **injetado** via `cost.*` e reportado como `0.0` quando desconhecido; nunca é inventado. Ver §10.

## 4. Contrato CLI

| Comando | Uso | Status |
|---|---|---|
| `gauntlet run` | inicia/retoma um run | implementado (loop + artefatos) |
| `gauntlet status` | mostra estado do(s) run(s) | implementado |
| `gauntlet report` | renderiza `summary.md` a partir dos artefatos | implementado |
| `gauntlet --version` | versão do pacote | implementado |

```text
gauntlet run [--config gauntlet.yaml] [--task "..."] [--from-file task.md]
             [--run-id ID] [--dry-run]
gauntlet status [--run-dir .storage/gauntlet/runs] [--run-id ID] [--json]
gauntlet report [--run-dir .storage/gauntlet/runs] [--run-id ID]
                [--format md|json] [--out PATH]
```

**Exit codes (contrato alvo):**

| Código | Significado |
|---|---|
| `0` | sucesso / PASS |
| `1` | STOP ou ESCALATE (sem checks verdes) |
| `2` | erro de configuração ou uso (YAML inválido, args inválidos) |
| `3` | erro interno |

Os códigos acima são aplicados pelo `run`; `status`/`report` retornam `0` (sucesso) ou `2` (uso inválido, ex.: `--run-id` inexistente). `--dry-run` encerra com `STOP`/`DRY_RUN` (exit `1`) sem executar comandos.

## 5. Configuração (`gauntlet.yaml`)

Campos mínimos: `version`, `task` **ou** `task_file`, `verify.commands`, `limits.*`. O restante tem defaults. Ver `gauntlet.example.yaml`.

```yaml
version: 1                       # obrigatório; suportado: 1
task: "Corrigir parsing de datas"  # XOR com task_file
task_file: null                  # caminho relativo ao config; exclusivo com task
scope:
  paths: ["src/**/*.py"]          # allowlist; vazia = sem restrição de paths
  max_files: 5                    # guardrail contra escopo crescente
verify:
  commands:                       # obrigatório; determinísticos, não-interativos
    - "python -m pytest -q"
    - "ruff check ."
  hkit_verify: false              # true -> executa hkit_command como check extra
  hkit_command: "hkit verify --diff --ratchet --layer all"
builder:
  agent: "claude"                 # rótulo informativo
  model: null
  repo: "."                       # raiz onde o comando roda e o diff é capturado
  command: null                   # ex.: "python -c '...'"; null = stub explícito
  fix_command: null               # nas rodadas 2+; recebe $GAUNTLET_FEEDBACK
  timeout_seconds: 900            # por invocação do builder/fix
cost:                            # injeção determinística; 0.0 = desconhecido
  spent_usd: 0.0
  per_round_usd: 0.0              # acrescentado por rodada executada
limits:
  max_rounds: 3                   # > 0
  timeout_seconds: 900            # > 0, por comando
  budget_usd: 2.00                # > 0
run_dir: ".storage/gauntlet/runs" # estado derivado; nunca commitar
```

Paths relativos em `builder.repo` e `task_file` são resolvidos em relação ao diretório do arquivo de config (`Config.base_dir`), tornando o run independente do CWD.

Validação fail-closed: YAML malformado, `version != 1`, ausência de `task`/`task_file`, ambos presentes, `verify.commands` vazio, `hkit_verify` não-booleano, `builder.command`/`fix_command` vazios, `cost.* < 0` ou limits `<= 0` geram `ConfigError` (exit `2`). Binário `hkit` ausente no PATH não é erro de config: o check `hkit-verify` falha com exit `127` e é redacionado em `verify.json`.

## 6. Formatos dos artefatos

Todos em `.storage/gauntlet/runs/<run-id>/` (invariante 7: `.storage/` não é commitado). `run-id` = `<UTC YYYYmmddTHHMMSSZ>-<hex4>`, imutável após criação.

### `task.md`
Markdown congelado no início do run, entrada canônica do Builder:
`# Task`, `## Goal`, `## Scope`, `## Acceptance criteria`, `## Constraints`.

### `changes` → `changes.patch` (+ `changes.json` opcional)
`changes.patch`: unified diff **real** capturado via `git diff HEAD --no-ext-diff` ao fim de cada rodada, incluindo arquivos untracked via `git diff --no-index`. Sem `builder.command`, contém apenas um comentário de stub explícito; em `--dry-run`, um comentário de dry-run.
`changes.json` (opcional): `{ "schema_version": 1, "files": ["src/x.py"], "insertions": 12, "deletions": 3 }`.

### `verify.json`
```json
{
  "schema_version": 1,
  "run_id": "20261130T143012Z-a1b2",
  "round": 1,
  "passed": false,
  "checks": [
    { "name": "python -m pytest -q", "command": "python -m pytest -q",
      "exit_code": 1, "passed": false, "duration_ms": 820,
      "excerpt": "[redacted]" },
    { "name": "hkit-verify", "command": "hkit verify --diff --ratchet --layer all",
      "exit_code": 0, "passed": true, "duration_ms": 1500,
      "excerpt": "", "dry_run": false }
  ],
  "scope": {
    "checked": true,
    "files": ["src/x.py"],
    "outside": [],
    "violation": false,
    "reason": ""
  },
  "builder": { "command": "python -c '...'", "exit_code": 0, "excerpt": "" },
  "dry_run": false,
  "redacted": true
}
```
`checks[].name` é o comando por padrão, ou o nome explícito quando o check é um objeto `{"name", "command"}` (caso do `hkit-verify`). `scope` e `builder` aparecem quando há diff/build; `excerpt` é sempre redacionado antes de gravar (invariante 2). Nenhum segredo/PII em artefatos.

### `decision.json`
```json
{
  "schema_version": 1,
  "run_id": "20261130T143012Z-a1b2",
  "round": 1,
  "outcome": "FIX",
  "reason_code": "CHECKS_FAILED",
  "terminal": false,
  "scope": { "checked": true, "files": ["src/x.py"], "outside": [],
             "violation": false, "reason": "" }
}
```
`scope` é incluído quando a checagem de escopo foi feita; em violação, `outside`/`reason` trazem a evidência.

### `summary.md`
Relatório humano: tarefa, decisão final + reason_code, rodadas usadas, custo USD, wall-clock, checks (green/red), arquivos tocados, motivo de parada e caminhos dos artefatos. Deve ser gerável apenas a partir de `decision.json` + `verify.json` + `changes.json`.

## 7. Modelo de decisão (core puro)

`decide(verify, progress, limits) -> Decision`, sem I/O. Regras em ordem de prioridade:

| # | Condição | Decisão | Terminal? |
|---|---|---|---|
| 1 | `dry_run` | `STOP` (`DRY_RUN`) | sim |
| 2 | `blocked` ou `critical_finding` | `ESCALATE` | sim (humano/oráculo) |
| 3 | `scope_violation` | `ESCALATE` (`SCOPE_VIOLATION`) | sim (intervenção humana) |
| 4 | `verify.passed` | `PASS` (`CHECKS_GREEN`) | sim (sucesso) |
| 5 | `rounds_used >= max_rounds` ou `elapsed >= timeout` ou `spent >= budget` | `STOP` (`MAX_ROUNDS`/`TIMEOUT`/`BUDGET`) | sim (limite atingido) |
| 6 | demais (`checks falharam`, há rodada e orçamento) | `FIX` (`CHECKS_FAILED`) | não (realimenta Builder) |

`PASS` = saída verde. `ESCALATE` = bloqueio externo/achado crítico/**escopo violado**, **não** é limite — exige decisão humana. `STOP` = limite atingido com motivo explícito. `FIX` = continuar o loop com feedback estruturado (`$GAUNTLET_FEEDBACK`). Nunca há auto-merge.

## 8. Estratégia de teste

Comparar **baseline agente único** (uma tentativa, mesmo `verify.commands`) vs. **Gauntlet** (build->verify->fix, `max_rounds: 3`) em 3 tarefas pequenas com oráculo determinístico:

- **T1** — bug off-by-one em função de lista (1 arquivo, 1 teste).
- **T2** — validação de entrada faltante + teste de regressão (1 arquivo).
- **T3** — refatoração pequena preservando API (2 arquivos, testes existentes).

Métricas por braço: checks verdes (0/1), rodadas até parar, custo USD, wall-clock, reason_code final. Gate de saída (roadmap): **>= 2/3** convergem com checks verdes no Gauntlet, custo/rodadas reportados, e nenhum artefato com segredo. O oráculo é determinístico; não há LLM-judge no MVP-1.

O harness do experimento (configs + scripts + protocolo de coleta) está em `docs/EXPERIMENT_T1_T3.md` e `experiments/` — reproduzível sem LLM-judge.

Testes automatizados (48 testes, `pytest` + `ruff`): `test_decision` cobre as regras (incl. `DRY_RUN`/`CRITICAL_FINDING`/`SCOPE_VIOLATION`); `test_store` cobre escrita atômica, redaction e listagem; `test_verifier` cobre comando real, timeout, dry-run, checks nomeados e `hkit_check`; `test_builder` cobre execução real, diff git, untracked, env de feedback/round e timeout; `test_scope` cobre glob recursivo, allowlist vazia, `max_files` e dedup; `test_loop` cobre PASS/FIX→MAX_ROUNDS/DRY_RUN, builder real, feedback entre rodadas, escopo→ESCALATE, hkit ausente→127 e custo determinístico; `test_cli` cobre run/status/report e exits `1`/`2`. Todos determinísticos, sem deps pesadas, usando `subprocess` com comandos-fake e repos git temporários.

## 9. Riscos e guardrails

- **Loop descontrolado:** `max_rounds`, `timeout_seconds`, `budget_usd` fail-closed e checados a cada rodada.
- **Escopo crescente:** `scope.paths` + `max_files`; diff fora do escopo -> ESCALATE.
- **Vazamento de segredo/PII:** redaction obrigatória de `excerpt`/logs antes de gravar; nenhuma escrita em Bronze.
- **Checks flaky:** comandos devem ser determinísticos; saída não-reprodutível é sinalizada em `verify.json` e não conta como PASS.
- **Injeção via texto da tarefa:** `task.md` é dado, não instrução de controle; Builder recebe escopo explícito.
- **Artefatos obsoletos:** `run-id` imutável; estado derivado só em `.storage/`, nunca commitado.
- **Integração hkit:** `verify.hkit_verify: true` acrescenta um check nomeado `hkit-verify` que executa `hkit_command` (default `hkit verify --diff --ratchet --layer all`) no mesmo timeout dos demais checks. Binário ausente → exit `127` e check falho (fail-closed), nunca crash. O hkit não é modificado.
- **Humano no comando:** `ESCALATE` exige decisão humana; sem auto-merge em nenhum cenário.

## 10. Real vs. limitado

| Item | Estado |
|---|---|
| `decide()` + regras de parada (`PASS`/`FIX`/`ESCALATE`/`STOP`/`DRY_RUN`/`SCOPE_VIOLATION`) | **real** (puro, testado) |
| `gauntlet --version`, parsing CLI, exit codes `0`/`1`/`2`/`3` | **real** |
| Config `gauntlet.yaml` (load/validação fail-closed, paths relativos ao config) | **real** |
| `RunStore` (escrita atômica, `run-id` imutável, redaction, `list_runs`) | **real** |
| `Verifier` (`subprocess` + timeout, captura exit/stdout/stderr/duração, `--dry-run`, checks nomeados) | **real** |
| `run` (loop `build→verify→fix`, limites `max_rounds`/`timeout`/`budget`) | **real** |
| `status` (scan de runs, `--json`, `--run-id`) | **real** |
| `report` (`--format md|json`, `--out`) | **real** |
| Redaction de segredos (`sk-`, `ghp_`, tokens env, `Bearer`) em artefatos | **real** |
| Builder/fix via `builder.command`/`fix_command`, `changes.patch` real (`git diff`), feedback `$GAUNTLET_FEEDBACK` | **real** (quando comando configurado; senão stub explícito documentado) |
| Checagem de escopo `scope.paths`/`max_files` no diff → `ESCALATE`/`SCOPE_VIOLATION` com evidência | **real** |
| Integração hkit (`hkit_verify: true` → check `hkit-verify`; binário ausente → exit `127`) | **real** |
| Custo USD (`spent_usd`) | **limitado**: valor injetado via `cost.*`, não medido automaticamente; `0.0` = desconhecido. `budget_usd` é checado em `decide()` |
| Agente real (Claude/Codex) como Builder | **limitado**: o comando é configurável pelo usuário; o Gauntlet não embute chamada a nenhum LLM |
| LLM-judge / best-of-N / worktrees / auto-merge | **fora do escopo do MVP-1** |

**Limites honestos do MVP-1:** o Gauntlet orquestra e audita; ele não mede custo por telemetria própria nem contém um agente LLM embutido — o comando de builder/fix e a injeção de custo são responsabilidade de quem configura o run. Ainda assim, o loop determinístico, o diff real, o enforcement de escopo e os artefatos auditáveis já alimentam o experimento T1–T3 (`docs/EXPERIMENT_T1_T3.md`). O gate de saída do experimento (`>= 2/3` convergirem, custo/rodadas reportados, zero segredos) depende da execução dos cenários com um builder configurado.
