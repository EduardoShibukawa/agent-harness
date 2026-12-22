---
type: Spec
id: SPEC-H32-filter
title: Exclude virtualenv and caches from the generated symbol map
description: "T04 on alti measured that the H31 generic symbol map captured only 67% of the oracle benefit (104.245 vs 81.177 median full-read chars). Root cause: map_rel_allowed (intel.rs:162-175) does not exclude .venv, and run_symbol_map ranks by bytes, so .venv/.../site-packages entries consume the 4000-char budget before any repo source appears. Fix: add .venv/ and common caches to the skip list. Pure, deterministic, Sans-IO; no product behavior beyond candidate selection. Requires explicit owner approval (item 1 of 2026-11-28 closeout)."
rag_index: false
tags: [spec, tokens, symbol-map, filter, dogfood]
related:
  - crates/hkit-cli/src/intel.rs
  - crates/hkit-cli/src/intel_tests.rs
  - docs/specs/SPEC-H31-symbol-map.md
  - .storage/dogfood-h24/h31/REPORT.md
created: 2026-11-28T00:00:00Z
updated: 2026-11-28T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
acs:
  - AC-1
  - AC-2
  - AC-3
---

# SPEC-H32-filter — Excluir virtualenv/caches do mapa de símbolos

## 1. Contexto e evidência

T04 (`.storage/dogfood-h24/h31/REPORT.md`) mediu no alti, com prompt cego e
`hy4-flash-free` (n=3): r5 sem mapa 151.840 chars de full-read (mediana), r6 com
mapa oráculo 81.177, r7 com o mapa genérico do H31 104.245 — o mapa gerado
captura 67% do benefício. O mapa real do H31 tem **7 entradas, todas
`.venv/.../site-packages`**: `map_rel_allowed` (`intel.rs:162-175`) não exclui
`.venv`, e `run_symbol_map` (`:231`) ordena por bytes decrescentes, de modo que
as dependências instaladas consomem o orçamento de 4.000 chars antes de
qualquer fonte do repositório aparecer. O efeito observado vem quase todo do
cabeçalho "read only the range you need", não dos símbolos.

Validação de baixo custo: com `.venv` removido da travessia, os 12 maiores
arquivos elegíveis no alti são todos fontes reais (`tests/...`,
`src/copilot/app.py`, `web/...`), incluindo `app.py` e `test_ui_js.py` do oráculo.

## 2. Aceite

- **AC-1:** `map_rel_allowed` (`crates/hkit-cli/src/intel.rs:162-175`) passa a
  excluir também `/`.venv/`, `/__pycache__/`, `/.mypy_cache/`,
  `/.pytest_cache/`, `/.ruff_cache/` e `/.cache/`. A lista de exclusão continua
  sendo uma única table de strings em `map_rel_allowed` (SUBTRACTION-FIRST,
  nenhuma abstração nova).
- **AC-2:** `run_symbol_map` continua puro e determinístico; ordenação
  `(size desc, rel path asc)` e todos os demais comportamentos inalterados.
- **AC-3:** Teste em `crates/hkit-cli/src/intel_tests.rs`: cria `.venv/...`
  com arquivo `.py` maior que um `src/keep.py`, chama `run_symbol_map`, e
  afirma que o mapa contém `src/keep.rs` e não contém nenhum caminho `.venv`
  (nem `__pycache__`). Atualizar o teste existente
  `test_symbol_map_cli_selection_skips_filtered_paths_and_extensions` para
  incluir os novos diretórios na lista de `skip` (cobre as exclusões).

## 3. Não-goals

- Sem `git ls-files` / priorização de arquivos versionados: a exclusão de
  `.venv` já ranqueia as fontes no topo; a adição de I/O de git tornaria o
  gerador não-puro e quebraria o contrato Sans-IO.
- Sem mudança em `build_symbol_map` (core), no contrato `HookDecision`, no
  adapter, em `harness.yaml`, no plugin global ou em qualquer worktree alti.
- Sem `mise run install`, push, PR, merge ou edição de Bronze.

## 4. Verificação (fail-closed)

`cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test -q`
e `hkit verify --diff --repo .` PASS com receipt fresco. O commit hook exige o
receipt — nunca `--no-verify` ou `--amend`.

## 5. Log

- 2026-12-11: AC-1..AC-3 citados por testes em `intel_tests.rs`
  (`test_symbol_map_cli_selection_skips_filtered_paths_and_extensions`,
  `test_symbol_map_cli_size_desc_path_asc_is_deterministic`,
  `test_symbol_map_skips_virtualenv_tree`); T01 criada; status `active`.
