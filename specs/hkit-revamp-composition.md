# SPEC: Revamp Arquitetural — Composição CLI (`hkit` Core + `hkit-dream` + Gold JSON)

> **Status:** Revised v3 — 0 P0, 2 P1 + P2s endereçados pós-recheck do Judge (2026-11)
> **Supersedes:** [`dream-loop.md`](dream-loop.md) (que definia o Dream Loop nativo em Rust).
> **Scope:** Simplificação estrutural do `agent-harness` (`hkit`) mantendo todos os invariantes de [CLAUDE.md](../CLAUDE.md), [ADR-H01](../docs/adr/ADR-H01-rust-functional-core-and-polyglot-split.md) e [ADR-H04](../docs/adr/ADR-H04-verification-ux-receipts-and-anti-slop-ratchet.md).

---

## 1. Problema & Motivação

O `hkit` nasceu na `MVP-1` como um guarda-costas mínimo e rápido (`hook`, `verify`, `route`, `attach`/`detach`, `doctor`). Até a `Wave 8`, porém, o binário único `hkit` cresceu para **18 subcomandos** em [cli.rs](../crates/hkit-cli/src/cli.rs) e **33 arquivos `.rs`** em `crates/hkit-cli/src/`, acumulando responsabilidades de experimentação LLM e pontes Python dentro do mesmo executável.

### Evidências verificadas de acoplamento e pontes no repositório atual
- **Orquestração LLM, evals & Dream Loop em Rust (`1.489` linhas)** sem ganho sobre Python:
  - `orchestrate_bot.rs` (628L), `dream_llm.rs` (221L), `dream_observability.rs` (227L), `dream_metrics.rs` (112L), `bootstrap.rs` (138L), `mine.rs` (82L), `verify_eval.rs` (81L).
  - `mine.rs` e `verify_eval.rs` são apenas pontes Rust que executam `uv run python data-ml/verify_eval.py`.
- **Acoplamento oculto Core → Python (6 `uv run python -c` embutidos no Rust):**
  - `route.rs:69` (`routing_outcomes`), `route.rs:319` (`module_health`), `intel.rs` e `tia.rs:42` (`co_change_pairs` via DuckDB), `bots.rs:236` (`session_signals.parquet` para telemetria `pi_session`), e `layers.rs:176` (que importa o símbolo privado `hkit_data.medallion._contains_unredacted_secret`).
  - Isso impede hoje que `hkit route`, `hkit intel`, `hkit tia`, `hkit curate --bots` e `hkit verify --layer etl` sejam verdadeiramente *zero-venv*.
- **Pontes e legado do produto vendorizado:**
  - `ptop`: cadeia `crates/hkit-cli/src/ptop.rs` (567L) → `harness/ptop.py` (151L) → binário `ptop` (com fallback `CARGO_MANIFEST_DIR`).
  - `harness/scripts/verify.py` (165L): legado `altpay` / UI smoke (referenciado em `harness.mk:109` e `tests/WORKSPACE-SMOKE.md`; o modo `--fast` já está morto pois não há `Makefile` nem `web/` na raiz).
  - *Nota de domínio:* `orchestrate_bot.rs` (loop Dreamer/Lucid/Architect) e `harness/scripts/orchestrate*.py` (955L — protocolo GOV-004 de *waves* Orca) **não** são duplicatas; a duplicação real está em `orchestrate_dispatch.py:analyse_quotas` vs. `hkit_core::quota::parse_orca_account_list_json`.
- **Teto de manutenção pressionado:** arquivos no limite de `750L` incluem `util.rs` (749L), `verify.rs` (742L), `run.rs` (725L), `route.rs` (713L), `config.rs` (704L) em `hkit-cli`, e `quota.rs` (714L) em `hkit-core`.

---

## 2. Objetivos & Não-Objetivos

### Objetivos
1. **Reduzir o Core Rust (`hkit`)** removendo os 7 módulos de ponte/Dream (`-1.489L`) e eliminando os 6 `python -c` embutidos (junto com o helper `util.rs:120` `run_uv_json_array`).
2. **Desacoplar via Composição CLI (padrão `git`/`kubectl`):** `hkit <subcomando>` despacha automaticamente para `hkit-<subcomando>` quando o comando não pertence ao Core.
3. **Corrigir a fronteira Rust vs. Python (ADR-H01):** consolidar `dream-loop`, `orchestrate --bot`, `bootstrap`, `mine` e `eval` em `hkit-dream` (Python/uv), e substituir leituras DuckDB inline por projeções Gold JSON (`Slice 1.5`).
4. **Composição por Contratos JSON:** comunicação entre Core e `hkit-dream` ocorre apenas via CLI/env e schemas versionados em `schemas/`.
5. **Compatibilidade explícita:** preservar 100% da interface para `hook`, `verify` (sem `--eval`), `route`, `run`, `intel`, `lsp`, `curate`, `doctor`, `init`, `attach`, `install-user` e `mise`. Os comandos de Lab migram explicitamente para `hkit dream <cmd>`, com todos os chamadores (`skills/dream_loop/SKILL.md`, `skills/bootstrap_dream_loop/SKILL.md`, `README.md`, `PLAN_MASTER.md`) atualizados no mesmo slice (*True Deletion*, sem aliases zumbis).

### Não-Objetivos
- **Não extrair `hkit-intel` nem criar crate extra:** `hook post` → `hook_state.rs` → `intel::refresh_jit_delta` → `lsp::query_delta` → `current_exe() lsp serve` exige `intel`/`lsp` no Core para manter o hot path `< 50ms`, além do limite `max_crates: 2` (`harness.yaml`) e do corte de Dream representar ~11,6% (`1.489L` de `12.889L`), não ~50%.
- **Não mover `curate`/`bots` para Python:** são Rust nativo acoplado a `collect_slop_metrics`, `load_active_packs`, ratchet e `blake3` (mover duplicaria código contra `CONVENTIONS B8`).
- **Não mover `run`/`ptop` para fora do Core:** `agent_shim.ts` e `opencode_plugin.ts` chamam `~/.local/bin/hkit run wrap`, e `ab_test.py` depende de `run start/end`.
- **Não mover `self_improve.py`/`ab_test.py`/`propose.py`/`diagnose.py`/`promote.py`** para `hkit-dream` nesta revisão (continuam em `harness/`).
- **Não relaxar invariantes:** Bronze READ-ONLY, zero segredos em argv/logs, `blake3` receipts fail-closed, `<= 750L`/arquivo.

---

## 3. Arquitetura Alvo (Composição)

```text
           ┌────────────────────────────────────────────┐
           │      hkit (Core Rust — único binário)      │
           │  - hook (pre/post/stop)   - run + ptop     │
           │  - verify + layers        - intel/lsp/tia  │
           │  - route (JSON Gold)      - curate / bots  │
           │  - doctor / init / attach / install-user   │
           │  - plugin dispatcher: hkit-*               │
           └──────┬─────────────────────────────┬───────┘
                  │ JSONs Gold (.storage/)      │ exec / PATH / uv
    ┌─────────────▼───────────┐         ┌───────▼──────────────────────┐
    │  data-ml (Medallion)    │         │  hkit-dream (Python / uv)    │
    │  - JSON projections     │         │  - dream-loop / orchestrate  │
    │  - verify-{etl,ui,api}  │         │  - bootstrap / mine / eval   │
    └─────────────────────────┘         │  - --contract-version        │
                                        └──────────────────────────────┘
```

### 3.1. `hkit` Core (`hkit-core` + `hkit-cli`)
Mantém em Rust: `hook`, `verify` (sem `--eval`), `route`, `run`/`ptop`, `intel`/`codeintel`/`lsp`/`tia`, `curate`/`bots`, `doctor`, `init`, `attach`/`detach`, `install-user`/`uninstall-user`, `mise`.

**Dispatcher de Plugins (`~60-80 LOC` em `main.rs`):**
1. **Sugestão de typo antes do dispatch:** comandos próximos de subcomandos nativos (ex.: `hkit verfy`) mantêm a sugestão `"did you mean verify?"` do `clap` em vez de cair em plugin ausente.
2. **Validação estrita de nome:** aceitar apenas `^[a-z][a-z0-9-]*$` (rejeitar `/` ou `..` antes de `Command::new`, prevenindo *path traversal*).
3. **Guarda de recursão:** incrementar e checar `HKIT_DISPATCH_DEPTH <= 1` (evita loop infinito se um plugin chamar `hkit` de volta com subcomando desconhecido).
4. **Ordem determinística de resolução para `hkit-<cmd>`:**
   - Diretório irmão de `std::env::current_exe()` (cobre `~/.local/bin/` mesmo quando hosts de hook não colocam `~/.local/bin` no `PATH`),
   - `PATH` do processo,
   - Fallback exclusivo para `dream`: `uv run --project <dir> hkit-dream`, com `<dir>` resolvido por `util::data_ml_dir` (ordem: `<repo>/data-ml/` → `HKIT_DATA_ML_DIR` → checkout de compilação `CARGO_MANIFEST_DIR`). O fallback de compilação é aceito conscientemente (o `hkit-dream` opera sobre `HKIT_REPO`, não sobre o checkout), e `hkit doctor` imprime qual origem foi resolvida.
   - Se nenhuma das três fontes resolver → exit `127` + `Hint:` (ex.: `uv tool install --editable <agent-harness>/data-ml` ou `export HKIT_DATA_ML_DIR=...`).
5. **Execução:** usar `std::os::unix::process::CommandExt::exec` no Unix (preserva `stdin`, TTY e sinais sem processo pai residente); em fallback não-Unix com `spawn`, mapear morte por sinal para `128 + sig`.

### 3.2. `hkit-dream` (Python via `uv`, em `data-ml/src/hkit_data/dream.py`)
- Consolida **apenas**: `dream-loop` (`status|quality|architect-report|cost|trace`), `orchestrate --bot`, `bootstrap`, `mine` e `eval` (movendo `data-ml/verify_eval.py` para dentro de `data-ml/src/hkit_data/` para entrar no *wheel*).
- Exposto em `data-ml/pyproject.toml` (`[project.scripts]` `hkit-dream = "hkit_data.dream:main"`).
- **Sem acoplamento por `ROOT = Path(__file__).parents[1]`:** resolve repositório exclusivamente via `--repo` / `HKIT_REPO`.
- **Config via Core:** obtém `pool_models` chamando `hkit route --pool <p> --format json` (sem duplicar parser de `harness.yaml`).
- **Isolamento de wrapper:** todas as chamadas a sub-agentes/LLMs (`opencode`, etc.) feitas pelo plugin exportam obrigatoriamente `HKIT_NO_WRAP=1` para não disparar sessões `hkit run wrap` espúrias.
- **Handshake de versão:** expõe `hkit-dream --contract-version` (constante de versão inteira/major em `hkit-core`, exigindo igualdade de *major* entre `hkit` e `hkit-dream`); `hkit doctor` (e `install-user`) detecta e reporta incompatibilidade entre `~/.local/bin/hkit` e `hkit-dream`.
- `verify-{etl,ui,api}` permanecem scripts próprios em `data-ml`, chamados pelo gate `hkit verify --layer` do Core.

---

## 4. Contrato Comum de Composição

1. **Env vars propagadas pelo dispatcher:**
   - `HKIT_COMPACT`: valores canônicos `1` | `0` (derivado de `--compact` / `--format`).
   - `HKIT_OUTPUT`: `normal` | `compact` | `json`.
   - `HKIT_REPO`: raiz git resolvida do `cwd` (com fallback para `cwd` fora de um repo git), definida pelo dispatcher **somente** se `--repo` não tiver sido passado nos args.
   - `HKIT_DISPATCH_DEPTH`: inteiro `1` no plugin filho.
   - `HKIT_NO_WRAP=1`: obrigatório em chamadas LLM originadas de plugins.
   - `TRACEPARENT` / `TRACESTATE`: preservados quando dentro de um `hkit run`.
2. **Exit codes padronizados:**
   - `0` = sucesso (`ok` / `PASS` / allow)
   - `1` = falha operacional / verificação reprovada (`FAIL`)
   - `2` = violação de policy/guardrail (`deny`) — nota: `clap` também usa `2` para erro de sintaxe no Core; plugins podem usar `64` (`EX_USAGE`) para erro de uso para não confundir com `deny`
   - `127` = plugin `hkit-<cmd>` ausente (com `Hint:` de instalação)
   - `128 + sig` = processo filho encerrado por sinal (em plataformas sem `exec`)
3. **Política de gate fail-closed para verificadores Python (`verify --layer`):**
   - Baseada na **aplicabilidade da camada** (`layers.rs:83/92`): se uma camada específica (`etl|api|ui`) for solicitada explicitamente, ou existir `manifest.json` da Medallion, ou houver inputs correspondentes em `LayerInputs`, e `data-ml`/`uv` estiver ausente ou falhar → **exit `1` (`FAIL`)**.
   - Caso contrário (ex.: repo Python comum rodando `hkit verify --layer all` sem artefatos ETL/UI/API) → *skip* explícito registrado no receipt.
4. **Regra de hook:** plugins `hkit-*` nunca interceptam nem são alvo de hooks `hkit hook`.
5. **Schemas versionados para artefatos que cruzam a fronteira após a revisão:**
   - `schemas/evidence_receipt.schema.json` (já existe).
   - `schemas/run_verdict.schema.json` (novo: contrato Rust `hkit run end` → Python `ab_test.py`).
   - `schemas/gold_projections.schema.json` (novo: contrato Python `medallion.py` → Rust `route`/`intel`/`tia`/`bots` para `routing_hit_rates.json`, `module_health_top.json`, `co_change_top.json`, `pi_telemetry.json`).

---

## 5. Plano de Migração Incremental (Slices Disjuntos)

### Pré-requisito de Segurança (antes ou junto ao Slice 1.5)
- Corrigir `crates/hkit-cli/src/route.rs:538` para passar `Authorization: Bearer ...` ao `curl` via `stdin` (`curl -K -`) em vez de `argv` (visível em `ps`), e remover `--centai-api-key`/`--deepseek-api-key` da CLI deixando apenas variáveis de ambiente.

### Slice 1 — Dispatcher de Plugins no Core (`main.rs`)
- Implementar `#[command(external_subcommand)]` com validação `^[a-z][a-z0-9-]*$`, sugestão de typo, `CommandExt::exec` no Unix, guarda `HKIT_DISPATCH_DEPTH <= 1`, resolução `current_exe() irmão` → `PATH` → `uv run --project <data_ml_dir> hkit-dream`, e propagação de `HKIT_*`.
- **Critério de aceite:** `hkit foo --bar` executa `hkit-foo --bar`; `hkit '/../x'` é bloqueado sem spawn; `hkit verfy` mantém sugestão do `clap`; `hkit missing` retorna exit `127` + `Hint:`.

### Slice 1.5 — Leituras Gold Somente em JSON (Desacoplamento real do Core)
- `medallion.py` passa a emitir projeções JSON compactas em Gold (`routing_hit_rates.json`, `module_health_top.json`, `co_change_top.json` com top-K por arquivo, e `pi_telemetry.json` para sessões `pi_session`, seguindo o padrão de `laya_weights.json`), validadas por `schemas/gold_projections.schema.json`.
- `route.rs`, `intel.rs`, `tia.rs` e `bots.rs` passam a ler exclusivamente esses JSONs, deletam os 5 `uv run python -c` DuckDB e deletam o helper `util.rs:120` (`run_uv_json_array`).
- `layers.rs:176` passa a invocar um **modo público dedicado** `hkit-verify-etl conservation --silver <parquet> --quarantine <parquet> --json` em vez de importar o símbolo privado `_contains_unredacted_secret`. O modo é um subcomando separado porque o modo atual exige `--baseline`/`--candidate` (`verify_etl.py:370-371`). Ele devolve `{"silver_rows", "quarantine_rows", "leaks"}`, ou seja, as mesmas três grandezas do script inline atual (contagens para a conservação `bronze_ingested` + contagem de vazamentos). Exit `!= 0` ou JSON inválido → `HG-ETL-*` **FAIL**, preservando o fail-closed.
- **Critério de aceite:** `rg -n '"python", "-c"' crates/` retorna vazio; `hkit route` e `hkit intel` funcionam sem `uv` no `PATH` (`intel` degrada apenas diagnósticos `ruff` de forma *fail-open* em `intel.rs:391`).

### Slice 2 — Consolidação Python (`hkit-dream`) + Remoção das Pontes Rust
- Criar `data-ml/src/hkit_data/dream.py` (absorvendo `data-ml/verify_eval.py`) e registrar `hkit-dream` em `data-ml/pyproject.toml`.
- Portar os **12 testes Rust** (`orchestrate_bot.rs:514-583`, `dream_*`, `bootstrap`, `mine`, `verify_eval`) para `pytest` no mesmo commit (offline pass/fail, fake-opencode, promoção multi-iteração).
- Remover `mine.rs`, `verify_eval.rs`, `bootstrap.rs`, `dream_llm.rs`, `dream_metrics.rs`, `dream_observability.rs` e `orchestrate_bot.rs` de `hkit-cli` (`-1.489L` Rust).
- Atualizar `skills/dream_loop/SKILL.md`, `skills/bootstrap_dream_loop/SKILL.md`, `README.md`, `PLAN_MASTER.md` e `mise.toml` para `hkit dream ...`.
- Adicionar checagem de `hkit-dream --contract-version` em `hkit doctor`.
- **Rollback:** `git revert` único do slice (remoção Rust e criação Python juntas no mesmo commit) + `doctor` alertando versões divergentes.

### Slice 3 — Consolidação `ptop`, Legado e Sync de Docs
- Deletar `harness/ptop.py` (`-151L` Python) e absorver o parse do binário `ptop` direto em `crates/hkit-cli/src/ptop.rs` (removendo `HKIT_PTOP_PYTHON` e o fallback `CARGO_MANIFEST_DIR`).
- Decidir explicitamente e executar remoção ou isolamento de `harness/scripts/verify.py` (cujo `--fast` já está morto) junto aos snapshots legados de `altpay`.
- Opcional no mesmo slice: substituir `orchestrate_dispatch.py:analyse_quotas` por `hkit route --quota-report --format json`.
- Alinhar drift documental: `ARCHITECTURE.md` (`<= 750L` e mapa atualizado com `run*`, `ptop`, `agent_shim`), `CLAUDE.md` (contagem real de skills), e `skills/bootstrap_dream_loop/SKILL.md` (remover referência inexistente a `bootstrap_dream_loop.rs`).

---

## 6. Critérios de Aceite Mensuráveis

1. **Latência do hot path:** `hkit hook pre` e `hkit hook post` com `p95 < 50ms` (`N >= 100` execuções, medido antes e depois) e **zero** spawn de `uv`/`python` em `hkit hook *`.
2. **Desacoplamento verificável:** `rg -n '"python", "-c"' crates/` vazio (incluindo remoção de `run_uv_json_array`) e `hkit route`/`hkit intel` operando sem `uv` no `PATH` (`intel` degrada apenas diagnósticos `ruff` em modo *fail-open*).
3. **Subtração líquida (LOC):** `>= -1.489L` em `crates/hkit-cli` (Slice 2) e `-151L` em `harness/ptop.py` (Slice 3), sem código Python novo além do port funcional de `dream.py`.
4. **Paridade de testes:** contagem total (`cargo test` + `pytest`) mantida ou superior, com os 12 testes de comportamento das pontes portados para `pytest`.
5. **Observabilidade de versão:** `hkit doctor` reporta presença, origem resolvida (irmão/`PATH`/`data_ml_dir`) e `--contract-version` de `hkit-dream`. Quando nenhuma fonte resolve (nem binário, nem `<repo>/data-ml`, nem `HKIT_DATA_ML_DIR`, nem checkout de compilação), `hkit dream ...` retorna `127` + `Hint:` sem quebrar `doctor`.
6. **Gate completo:** `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && mise run test-all && mise run ci-gate` verdes.
