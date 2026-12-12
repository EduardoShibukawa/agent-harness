# Duplicate Blocks Audit — DFOOD3-T7 (report-only)
Escopo: `crates/`, `src/`, `harness/scripts/`, `data-ml/src/`, `adapters/` (163 arquivos). HEAD `ebf71a6fa1ed9d96d856f9e348a02a835f0e7443`.
Medição atual: `count_duplicate_blocks(..., 8)` = **74** (baseline ratificado 75; drift -1).
Runs maximais (>=8 linhas normalizadas, cross-file): **17**, cobrindo **193** linhas-fonte.

## 1. Runs maximais encontrados (par-a-par)

| # | Arquivo A (linhas) | Arquivo B (linhas) | L | Classificação |
|---|---|---|---:|---|
| 1 | adapters/opencode_plugin.ts:3-16 | adapters/pi_extension.ts:3-16 | 13 | genuíno (refatorável) |
| 2 | adapters/opencode_plugin.ts:76-88 | adapters/pi_extension.ts:36-48 | 12 | boilerplate idiomático |
| 3 | adapters/opencode_plugin.ts:121-132 | adapters/pi_extension.ts:66-77 | 11 | genuíno (refatorável) |
| 4 | adapters/opencode_plugin.ts:135-143 | adapters/pi_extension.ts:89-97 | 9 | boilerplate idiomático |
| 5 | adapters/opencode_plugin.ts:168-191 | adapters/pi_extension.ts:122-145 | 22 | genuíno (refatorável) |
| 6 | adapters/opencode_plugin.ts:282-290 | adapters/pi_extension.ts:205-213 | 9 | boilerplate idiomático |
| 7 | adapters/opencode_plugin.ts:292-301 | adapters/pi_extension.ts:221-230 | 10 | boilerplate idiomático |
| 8 | adapters/opencode_plugin.ts:312-327 | adapters/pi_extension.ts:241-256 | 15 | genuíno (refatorável) |
| 9 | adapters/opencode_plugin.ts:329-338 | adapters/pi_extension.ts:258-267 | 10 | boilerplate idiomático |
| 10 | crates/hkit-cli/src/main.rs:85-93 | crates/hkit-cli/src/route.rs:119-127 | 9 | boilerplate idiomático |
| 11 | crates/hkit-cli/src/mine.rs:59-70 | crates/hkit-cli/src/verify_eval.rs:56-67 | 10 | fixture de teste aceitável |
| 12 | crates/hkit-cli/src/run.rs:40-47 | crates/hkit-cli/src/run_wrap.rs:19-26 | 8 | genuíno (refatorável) |
| 13 | crates/hkit-cli/src/run.rs:96-116 | crates/hkit-cli/src/run_wrap.rs:74-94 | 21 | genuíno (refatorável) |
| 14 | data-ml/src/hkit_data/medallion.py:327-335 | data-ml/src/hkit_data/reporting.py:220-228 | 9 | boilerplate idiomático |
| 15 | harness/scripts/run_langfuse_eval.py:200-209 | harness/scripts/setup_langfuse_evals.py:36-45 | 9 | boilerplate idiomático |
| 16 | src/copilot/routing/slots.py:309-316 | src/copilot/routing/topic_lexicon.py:421-428 | 8 | boilerplate idiomático |
| 17 | src/copilot/tools/write_tools/offers.py:37-45 | src/copilot/tools/write_tools/outreach.py:36-44 | 8 | boilerplate idiomático |

Verificação de uma localização: `sed -n '168,191p' adapters/opencode_plugin.ts` (deve coincidir com `sed -n '122,145p' adapters/pi_extension.ts`).

## 2. Falsos agrupamentos (bug de contagem, descrito, não corrigido)

`count_duplicate_blocks` (crates/hkit-core/src/complexity.rs) desliza uma janela de `min_lines` (8) linhas normalizadas e conta **cada janela distinta** que aparece em >=2 arquivos. Para uma região duplicada de L linhas normalizadas, o detector emite L-7 "blocos", não 1. Os 74 medidos são a soma de (L-7) sobre os 17 runs acima (13-7 + 12-7 + ... = 74); nenhum par aparece em 3+ arquivos (todas as chaves têm exatamente 2 arquivos). Teste mental: duas cópias de 16 linhas idênticas => 9 "duplicate blocks" para uma única duplicação. Correção (não aplicada aqui, outro dono): contar runs maximais, ou exigir janelas não-sobrepostas.

Verificação do bug: `grep -n "normalized.windows(window)" crates/hkit-core/src/complexity.rs`.

## 3. Recomendação priorizada

1. Extrair módulo tracer compartilhado entre os dois adapters (runs 1,3,5,8) — ~61 LOC removidas (de 111 cobertas pelos 9 runs de adapter, 50 são boilerplate de tipos/campos/mapeamentos).
2. Extrair helper de bootstrap de trace em `hkit-cli` (runs 12-13: `gen_ai_system` + env slice + `start_root_trace`) — ~29 LOC removidas.
3. (opcional, baixo valor) compartilhar constante de dias-da-semana (run 16) — ~8 LOC.

Restante (95 LOC em runs 2,4,6,7,9,10,11,14,15,17) é boilerplate idiomático/scaffold de teste; não vale refatorar. Veredito: **74 não é piso honesto de duplicação refatorável** (duplicação genuína ≈90 LOC em 2 hotspots); o número é inflado ~4,3x pelo contador de janelas deslizantes.

## Comandos de verificação

- HEAD: `git rev-parse HEAD`
- Medições: `python3` com o script de auditoria (walk de escopo + janelas de 8) reproduz 74; runs maximais = 17.
- Localizações: `sed -n '<ini>,<fim>p' <arquivo>` conforme tabela acima.

## Addendum (coordinator, pós-merge) — contador corrigido com trade-off

O bug da seção 2 foi corrigido em `61ae774`: janelas **não-sobrepostas** (`chunks`) em vez de deslizantes. Resultado no repo: `duplicate_blocks 74 → 0`. Trade-off honesto: a contagem alinhada elimina a inflação ~4,3x, mas fica **cega a duplicação desalinhada** (runs 1–8 dos adapters, por exemplo, começam em offsets diferentes nos dois arquivos e não são contadas). O novo 0 é piso conservador fail-closed-friendly.

**Round 4 (entregue em `e5529a3`, 2026-11-24):** `count_duplicate_blocks` passou a contar runs maximais por par, independentemente de alinhamento. Testes em `complexity.rs`: região desalinhada conta 1 run, região de 16 linhas conta 1 run, bloco repetido no mesmo arquivo conta 0. O baseline atual é `duplicate_blocks = 20` em `.storage/slop-baseline.json`. O item de trabalho futuro acima está fechado.
