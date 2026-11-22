# Wave 6 — Multi-Layer Verifiers (`verify/2`): ETL, UI L0–L3, API/OTel

**Base:** `main @ f0e12e7` · **Worktree:** `wave6-verifiers` · **Custo:** `$0` (opencode free models)
**Data:** 2026-11-21

## 1. Entregas

| ID | Entrega | Artefatos |
| :--- | :--- | :--- |
| W6.1 | Contrato unificado `verify/2` + veredito visual | `schemas/verify_report.schema.json`, `schemas/visual_judge_verdict.schema.json`, `verify_common.py` |
| W6.2 | ETL verifier DuckDB + sandbox APFS | `data-ml/src/hkit_data/verify_etl.py`, `hkit verify --layer etl` |
| W6.3 | UI L0/L1 + pixel diff L2 + juiz L3 offline | `data-ml/src/hkit_data/verify_ui.py`, `hkit verify --layer ui` |
| W6.4 | OpenAPI breaking diff + OTel budget | `data-ml/src/hkit_data/verify_api.py`, `hkit verify --layer api` |
| Integração | Dispatch Rust preservando comportamento antigo | `crates/hkit-cli/src/layers.rs`, `verify.rs`, `main.rs` |

Todos os verifiers persistem relatórios validados em `.storage/verify/runs/<run_id>.json`
(gitignored). Nenhum segredo/PII é gravado: amostras de linhas alteradas usam apenas
`hash(t)`, nunca valores brutos.

## 2. Evidência verificada

### 2.1 Testes (executados, não inferidos)

| Suíte | Resultado |
| :--- | :--- |
| `cargo fmt --all -- --check` | limpo |
| `cargo clippy --workspace --all-targets -- -D warnings` | limpo |
| `cargo test` | **42 passed** (15 CLI + 27 core) |
| `uv run ruff format --check .` / `ruff check .` | limpo, **0** suppressions |
| `uv run pytest -q` | **38 passed** |
| `hkit verify --layer all` (com flags W6) | **PASS**, `tests_run=80, passed=80, failed=0` |

Cobertura negativa real por módulo:

- **ETL (13 testes):** coluna removida/renomeada/tipo quebrado, mutação de linha via
  `SUM(CAST(hash(t) AS DECIMAL(38,0)))` + anti-join simétrico, PK duplicada, conservação
  `bronze = silver + quarantine`, vazamento `sk-...`, idempotência 2×, sandbox APFS não muta
  o baseline (sha256 antes/depois), entrada em arquivo único.
- **UI (5 testes):** `trace.zip` sintético com console error + HTTP 500 + `X-Request-Id`
  resumido em `< 4 KB`; colisão AABB; overflow horizontal; axe crítico; `contact_sheet.png`
  e `affected_selectors` a partir do bbox; L3 offline `SKIPPED_OFFLINE` válido contra
  `visual_judge_verdict.schema.json`.
- **API (9 testes):** rota removida, parâmetro obrigatório novo, campo de response removido,
  tipo incompatível, segredo em atributo de span, N+1 (`> +20%` e `>= +2` spans), p95
  (`> 1.5x` e `> +100ms`), contrato estável.

### 2.2 Smoke com dados reais do Medallion

Medallion gerado a partir do Bronze **read-only** (`bronze=2235`, `silver=2234`,
`quarantine=1`, conservação OK). Sobre `records.parquet`:

| Cenário | Veredito | Regras |
| :--- | :---: | :--- |
| baseline vs. cópia idêntica + manifest + idempotência | **PASS** | — |
| mutação de linhas (5 de 2234) | **FAIL** | `HG-ETL-ROW-DRIFT`, `HG-ETL-ANTIJOIN` |
| coluna removida (`redaction_count`) | **FAIL** | `HG-ETL-SCHEMA-REMOVED`, `HG-ETL-ROW-DRIFT` |

UI: trace limpo + diff de 4% em `#a` → PASS, `contact_sheet.png`, `l2.json` com
`affected_selectors=["#a"]`, juiz `SKIPPED_OFFLINE` sem crash.
API: contrato estável + spans estáveis → PASS; rota removida + `Bearer` em atributo →
FAIL (`HG-API-ROUTE-REMOVED`, `HG-API-SECRET-LEAK`).

### 2.3 Fronteira Bronze e isolamento

- Smoke do `alti` em worktree detached descartável `/tmp/alti-hkit-w6-smoke`; removida ao final.
- `git -C /Users/shibuka/orca/workspaces/alti/grouper status --porcelain` → **0 linhas**.
- `opencode.db`, `~/.claude`, `~/.gemini`, `~/.pi` abertos apenas em modo leitura.

## 3. Orçamentos e anti-slop

- **2 crates** Rust; maiores arquivos: `main.rs` 628L, `layers.rs` 333L, `verify.rs` 506L
  (todos `<= 650L` pós-`fmt`).
- Python: `verify_ui.py` 650L, `verify_etl.py` 396L, `verify_api.py` 342L,
  `verify_common.py` 173L (todos `<= 750L` pós-`ruff format`).
- `CLAUDE.md` 31L; `0` `#[allow(`, `# noqa`, `# type: ignore`, `@ts-expect-error`;
  `.storage/` com `0` arquivos rastreados.
- L3 nunca faz chamada de rede: resolve `hkit route --pool vision_judge`, mas sem
  `HKIT_VISION_ENDPOINT` (ou em `LLM_MODE=deterministic`) devolve `SKIPPED_OFFLINE`.

## 4. Limites conhecidos (não são regressões)

1. **OpenAPI apenas JSON.** YAML exigiria dependência nova; o brief proíbe bloat. Specs YAML
   falham fechado com `HG-API-OPENAPI-INVALID`.
2. **L3 é offline por design nesta wave.** O caminho live (endpoint configurado) devolve
   PASS/FAIL estrutural; julgamento visual por LLM fica para a wave de orquestração de visão.
3. **UI pixel diff é stdlib puro** (zlib PNG 8-bit RGB/RGBA, sem interlace). Formatos exóticos
   falham fechado com `HG-UI-PIXEL-INVALID` em vez de silenciar.
4. **ETL idempotência** compara checksums e digest do candidato; não reexecuta o pipeline
   upstream (responsabilidade do produtor).

## 5. Comandos de reprodução

```bash
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test
cd data-ml && uv run ruff format --check . && uv run ruff check . && uv run pytest -q
hkit verify --diff --ratchet --layer all
hkit hook stop
```

## 6. Auditoria

Workers Orca (`opencode`, `$0`): W6.2/W6.3/W6.4a/W6.1b em paralelo; auditoria cross-model
Gate 0/1/2 em `cent-ai/hy4-flash-free` (família diferente). Correções dirigidas aplicadas:
anti-join simétrico, restauração da resolução `vision_judge`, e redução de `main.rs` de 681
para 628 linhas movendo o grupo Clap para `layers.rs`.
