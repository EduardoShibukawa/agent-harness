# SPEC: Verifier / Eval Contínuo de Eficiência em 2 Camadas (Camada 1 Determinística + Camada 2 Ratchet Monotônico)

> **Status:** Approved v3.1 — Consenso `VERDICT: PASS` com Claude Opus 5.5 (0 P0, 0 P1; 2 P2 finais incorporados)
> **Provenance:** Originado da Seção 4 do benchmark A/B no `alti` @ `4f9f1a6` (`opencode/hy4-flash-free`, harness `main` @ `01694d0`)
> **Scope:** Prevenir regressões silenciosas de entrega/orçamento de hints e regressões empíricas de tokens/atrito sem introduzir flakiness ou latência de LLM no `hkit verify` síncrono. Respeita [CLAUDE.md](../CLAUDE.md) e [CONVENTIONS.md](../CONVENTIONS.md).

---

## 1. Problema & Motivação

1. **Falhas silenciosas de integração/orçamento (resolvidas em `85a34a8` e `01694d0` + lacunas descobertas na auditoria):**
   - Payloads reais do OpenCode v2 (`raw.result.content` array) e formato `grep` (`/abs/path:\n  Line N:`) exigem contrato de replay completo.
   - `read` e `shell` queimavam slots H2 antes do 1º `edit`; no fallback v2 sem `ctx.tool.hook` ([opencode_plugin.ts:642-648](../adapters/opencode_plugin.ts#L642-L648)), `tool.execute.after` ainda pode ser chamado sem `output`, consumindo slot sem anexar contexto.
   - `pi_extension.ts:345-352` descarta `ev.content` quando é `string` (`Array.isArray(ev.content) ? ev.content : []`).
   - O filtro `/health` em `codeintel.rs:258-262` faz match exato (não captura `/v1/health`), e `hints.rs:164` (`search_lines`) usa `routes.first()` sem filtrar rotas de infra.
2. **Lacunas no eval ([harness/eval.py](../harness/eval.py) + [harness/ab_test.py](../harness/ab_test.py)):**
   - `compare_golden()` (`eval.py:303-347`) usa `abs(diff_pct) <= tolerance_pct`: melhorias marcam `FAIL`. Tornar a comparação monotônica sem endurecer `telemetry_complete()` (`eval.py:60-67`) transformaria perda silenciosa de telemetria (`tokens=0` com `llm_calls>0`) em `PASS`.
   - `RunMetrics` não captura `tokens_reasoning`, `tokens_cache_read`, `active_tokens`, `cache_hit_ratio`, `full_reads`, `range_reads`, `explore_before_edit`, `hints_claimed`, `hints_delivered`, `hints_search`, `hints_edit`.
   - `harness/tests/` está fora de `mise run test-all` (`pyproject.toml` define `testpaths = ["tests"]`, e 11 testes legados em `test_harness_contract.py` / `test_harness_install.py` já falham por artefatos removidos como `Makefile` e `scripts/release.py`).

---

## 2. Objetivos, Não-Objetivos & Design Gates por PR

### Não-Objetivos (Hard Constraints)
- **Zero LLM ao vivo em `hkit verify` ou `hkit hook stop`:** loop síncrono permanece 100% offline e determinístico.
- **Fonte única de métricas de eficiência:** `harness/eval.py` + `harness/efficiency_eval.py` são a única fonte; **não** duplicar essas métricas em `crates/hkit-core/src/metrics.rs`.
- **Não consertar os 11 testes legados obsoletos** de `test_harness_contract.py` / `test_harness_install.py` neste escopo (registrados como follow-up separado para regra 6 *True Deletion*).
- **Orçamento de arquivo `<= 750L`** (`harness.yaml` `slop_budget.max_file_lines: 750` e `CONVENTIONS.md`): nunca tocar `config.rs` (748L) nem `verify.rs` (742L); manter `opencode_plugin.ts` (724L), `codeintel.rs` (722L) e `ab_test.py` (677L) abaixo de `750L`.
- **Bronze READ-ONLY:** qualquer execução ao vivo de `eval-efficiency` sobre `alti` ocorre apenas em worktree git descartável e destacada em `alti @ 4f9f1a6`, nunca em `protected_paths`.

### Plano de Entrega em 3 PRs (cada um com Design Gate `<= 10` linhas)

#### PR-A — Camada 1: Invariantes Determinísticos, Fixes de Contrato & Telemetria Mínima
- **Target:** Contratos de entrega/orçamento/filtro `/health` + telemetria de spans em adapters.
- **Files (`<= 8`):** `crates/hkit-cli/src/codeintel.rs`, `crates/hkit-cli/src/hints.rs`, `crates/hkit-cli/src/hints_tests.rs`, `adapters/opencode_plugin.ts`, `adapters/opencode_plugin.test.ts`, `adapters/pi_extension.ts`, `adapters/pi_extension.test.ts`, `mise.toml`.
- **Non-Goals:** Não alterar `hook.rs` (719L), `config.rs` (748L), `verify.rs` (742L) ou `harness/*.py`.
- **Deepest module:** `is_infra_route` compartilhado em `codeintel.rs` + `build_post_hint` validado via replay E2E em `hints_tests.rs`.

#### PR-B — Camada 2A: `harness/eval.py` Monotônico, `RunMetrics` Estendido & CI Wiring
- **Target:** Extração DuckDB ordenada (`WITH ORDINALITY`), `telemetry_complete` fail-closed, `recompute_derived_metrics`, `compare_golden()` one-sided e wiring seletivo em `mise.toml`.
- **Files (`<= 7`):** `harness/eval.py`, `harness/queries/spans.sql`, `harness/queries/metrics.sql`, `harness/eval_fixtures.py`, `harness/tests/test_eval_pipeline.py`, `harness/tests/test_self_improve.py` (se necessário para novos campos), `mise.toml`.
- **Non-Goals:** Não rodar LLM ao vivo, não alterar `promote.py`, não ligar os 11 testes legados obsoletos em `test-harness`.
- **Deepest module:** `EvalPipeline` (`eval.py`) computando todas as métricas em 2 scans DuckDB (`< 1s` para 100 runs).

#### PR-C — Camada 2B: Baseline Trifásico, Mediana `N >= 3` & `mise run eval-efficiency`
- **Target:** Runner de eficiência trifásico, ingestão `opencode session export`, schema Draft 2020-12 (`jsonschema` no root `pyproject.toml`), mediana/outlier.
- **Files (`<= 8`):** `pyproject.toml`, `uv.lock`, `schemas/efficiency_baseline.schema.json`, `harness/golden/alti_efficiency_baseline.json`, `harness/efficiency_eval.py` (obrigatório), `harness/ab_test.py`, `harness/tests/test_efficiency_eval.py`, `mise.toml`.
- **Non-Goals:** Não mutar `current_ratchet` automaticamente; não tornar o gate contra `no_harness` bloqueante até re-medir os 3 braços com `N >= 3`.
- **Deepest module:** `harness/efficiency_eval.py` isolando baseline loading, `opencode session export` parsing, mediana e veredito (`PASS` / `FAIL` / `INCONCLUSIVE`).

---

## 3. Especificação Técnica Detalhada

### 3.1 Camada 1 — Fixes de Produção, Contratos & Telemetria (PR-A)

#### A. Filtro `/health` e Invariantes em `crates/hkit-cli`
1. **Fix em `codeintel.rs` (722L) e `hints.rs` (304L):**
   - Definir `pub(crate) fn is_infra_route(key: &str) -> bool` em `codeintel.rs` verificando o último segmento do path (`key.rsplit('/').next()` em `{"health", "healthz", "ready", "readyz", "metrics"}`), capturando `/health` e `/v1/health`.
   - Aplicar `!is_infra_route(&token.key)` em `codeintel::route_partners` (`codeintel.rs:258-262`) **e** em `hints::search_lines` (`hints.rs:164`: `.iter().find(|r| !is_infra_route(&r.key))`).
2. **Testes determinísticos em `crates/hkit-cli/src/hints_tests.rs` (sem wall-clock flaky):**
   - **Replay E2E com git temporário:** inicializar repo temp com `-c user.name=test -c user.email=test@example.com` e limpar `HKIT_HINTS` no escopo do teste. Incluir:
     - `src/api.py` (`> 200` linhas, `APIRouter(prefix="/v1")`, `@router.get("/health")` e `@router.get("/overdue")` — escolhido para ordenar *depois* de `/v1/health`!),
     - `src/ui.ts` consumindo `/v1/overdue`,
     - commit normal (`src/api.py` + `tests/test_api.py`),
     - commit em massa (`> 20` arquivos contendo `src/api.py` + `docs/noise.md` + 20 arquivos extras).
   - Validar via `run_hook_post` / `build_post_hint`:
     - `grep` formato OpenCode v2 emite `kind = "search"` com span AST + `/v1/overdue` e **zero** `/health` ou `/v1/health`.
     - Estender `read_and_shell_tools_never_consume_edit_hint_slots` para afirmar ausência de `.storage/hint_warnings.json` (0 slots gravados) antes de `grep`/`edit`.
     - `edit` em `src/api.py` sugere `tests/test_api.py` e `src/ui.ts`, excluindo `docs/noise.md`.
     - Teto de sessão/dia: máximo **6** hints, **1.536 B** total, **<= 400 B** por hint, deduplicação por `id`.
   - **Invariantes observáveis de cache (zero asserts de ms e zero mocks internos):**
     - Verificar que, após o scan frio que popula `.storage/intel_cache.json` e `.storage/co_change_git.json`, uma segunda chamada `cached_facts_for_paths` preserva os bytes exatos de `.storage/intel_cache.json` (`dirty` não dispara re-escrita, `codeintel.rs:117-123`) e `co_change_git.json.head == HEAD` reutilizando os mesmos partners. Profiling de latência fica opcional em teste `#[ignore]`.
   - **Contrato `claude_settings.json` em `hints_tests.rs`:** usar `include_str!("../../../adapters/claude_settings.json")` para validar JSON válido e matcher `PostToolUse` cobrindo `Bash|Edit|Write|MultiEdit|Grep|Glob` com comando `hkit hook post` (sem tocar `config.rs` 748L).

#### B. Adapters (`opencode_plugin.ts` & `pi_extension.ts`)
1. **Atributos no span `tool.call` (NÃO em `hook.post` event e SEM `hkit.hint_kind`):**
   - `hkit hook post` (`hook.rs:340-343`) emite apenas `hookSpecificOutput.additionalContext`, portanto os adapters **não** emitem `hkit.hint_kind` (derivado em `eval.py` via `code.function`).
   - Os atributos abaixo vão direto no span **`tool.call`** (preserva `anomalies.sql` e evita projetar `events_json` em `metrics.sql`):
     - `hkit.read_mode`: emitido apenas na chamada inicial (`tool.execute.before` / `toolCall(tool, args)`), para `tool ∈ {"read", "view_file"}`: `"range"` se `args.limit != null` (número) ou `(typeof args.offset === "number" && args.offset > 0)`; caso contrário `"full"`.
     - `hkit.hint_claimed`: `"true"` quando `res.context` for string não vazia, `"false"` quando `hook("post", ...)` executou sem retornar contexto (omitido se pre-denied).
     - `hkit.hint_delivered`: `"true"` somente quando o append no output/result do host realmente ocorreu; `"false"` caso contrário.
   - **Plumbing v1/v2 de `hint_delivered`:** `tool.execute.after` aceita um callback opcional `deliver?: (ctx: string) => boolean`. No v1 (default), faz append em `output.output` quando `typeof output?.output === "string"`; no v2 (`registerV2ToolHooks`), passa `(ctx) => appendRawResultContext(raw, ctx)` (onde `appendRawResultContext` retorna `boolean`). Os atributos `hkit.hint_claimed` e `hkit.hint_delivered` são gravados no span `tool.call` **após** chamar `deliver` (antes de fechar/remover `toolSpans`).
2. **Tokens estendidos em `llm.call` (`opencode_plugin.ts`):**
   - Capturar quando numéricos finitos `>= 0`:
     - `tokens.reasoning` -> `gen_ai.usage.reasoning_tokens`
     - `tokens.cache?.read` -> `gen_ai.usage.cache_read.input_tokens`
     - `tokens.cache?.write` -> `gen_ai.usage.cache_creation.input_tokens`
   - *Orçamento de linhas:* `opencode_plugin.ts` tem `724L`; compactar lookups duplicados de `toolArgs`/`toolSpans` (ex.: helper `popCallEntry`) para manter o arquivo final `<= 735L` (abaixo do teto `750L`).
3. **Fixes & testes em `pi_extension.ts` + `pi_extension.test.ts`:**
   - Respeitar `process.env.HKIT_BIN?.trim() || "hkit"` em `runHkit` (`pi_extension.ts:30`).
   - Em `tool_result` (`pi_extension.ts:345-352`), quando `typeof ev.content === "string"`, preservar `[{ type: "text", text: ev.content }, { type: "text", text: res.context }]` em vez de descartar `ev.content`.
   - Gravar `hkit.read_mode`, `hkit.hint_claimed` e `hkit.hint_delivered` no `PiTracer` em `tool.call`.
   - Criar `adapters/pi_extension.test.ts` e rodar `bun test adapters/opencode_plugin.test.ts adapters/pi_extension.test.ts` em `mise.toml` (`[tasks.test-adapters]`).
   - Em `opencode_plugin.test.ts`, manter testes 100% determinísticos sem skips condicionais (`B3`/`B5`): validar `raw.result.content`, `raw.result.output`, `raw.output`, fallback sem `output` (`claimed=true, delivered=false`) e novos atributos; o replay contra o `hkit` real fica coberto pelo teste Rust E2E em `hints_tests.rs`.

---

### 3.2 Camada 2A — `harness/eval.py` Monotônico, `RunMetrics` Estendido & CI Wiring (PR-B)

#### A. Extensão de `RunMetrics`, `recompute_derived_metrics` & Extração DuckDB
1. **Campos adicionados ao final de `RunMetrics`** (após `ended_at`, com defaults para retrocompatibilidade com `promote.py`, `test_self_improve.py` e `ab_test.py`):
   - `tokens_reasoning: int = 0`
   - `tokens_cache_read: int = 0`
   - `active_tokens: int = 0` (`tokens_input + tokens_output + tokens_reasoning`)
   - `cache_hit_ratio: float = 0.0` (`tokens_cache_read / (tokens_cache_read + tokens_input)` se denom `> 0`, senão `0.0` — documentado para semântica OpenCode/Anthropic onde `tokens_input` exclui cache read)
   - `read_calls: int = 0` (total de spans `tool.call` de leitura `read`/`view_file`)
   - `full_reads: int = 0`
   - `range_reads: int = 0`
   - `explore_before_edit: int = 0`
   - `hints_claimed: int = 0`
   - `hints_delivered: int = 0`
   - `hints_search: int = 0` (derivado: `hint_delivered == "true"` e `code.function.strip().lower()` em `EXPLORE_SEARCH_TOOLS`)
   - `hints_edit: int = 0` (derivado: `hint_delivered == "true"` e `code.function.strip().lower()` em `MUTATING_TOOLS`)
2. **Helper único `recompute_derived_metrics(metrics: RunMetrics) -> RunMetrics` em `harness/eval.py`:**
   - Recalcula `tokens_total = tokens_input + tokens_output`, `active_tokens = tokens_input + tokens_output + tokens_reasoning`, `cache_hit_ratio`, e `token_efficiency = round(tokens_output / max(1, tool_calls_total), 6)`. Usado por `EvalPipeline.extract_metrics`, `ab_test.py` e `efficiency_eval.py`.
3. **Ordenação determinística e definição de `explore_before_edit`:**
   - `harness/queries/spans.sql` usa `UNNEST(scope_span.spans) WITH ORDINALITY AS span_table(span, span_ordinal)` e expõe `span_ordinal`.
   - `harness/queries/metrics.sql` usa `ORDER BY run_id, start_ns, span_ordinal` (desempate determinístico em timestamps de resolução ms).
   - `MUTATING_TOOLS` em `eval.py` espelha exatamente `crates/hkit-cli/src/hook_state.rs:83-92` (garantido por teste de paridade em `harness/tests/test_eval_pipeline.py` lendo a constante Rust).
   - `EXPLORE_TOOLS = frozenset({"read", "view_file", "grep", "glob", "grep_search", "find_by_name"})` e `EXPLORE_SEARCH_TOOLS = frozenset({"grep", "glob", "grep_search", "find_by_name"})`.
   - Normalizar `tool = str(attrs.get("code.function") or "").strip().lower()`: conta spans em `EXPLORE_TOOLS` até o primeiro span em `MUTATING_TOOLS`; se não houver span mutável, `explore_before_edit = total de exploração`.
4. **Endurecimento de `telemetry_complete(metrics)` (Fail-Closed #5):**
   - `telemetry_complete` exige:
     1. `metrics.llm_calls > 0 or metrics.tool_calls_total > 0`;
     2. se `metrics.llm_calls > 0`, então `metrics.tokens_input + metrics.tokens_output > 0`;
     3. se o trace tiver instrumentação de `read_mode` (`metrics.full_reads + metrics.range_reads > 0`), então `metrics.full_reads + metrics.range_reads == metrics.read_calls` (traces legados sem `hkit.read_mode` permanecem compatíveis).

#### B. `compare_golden()` One-Sided com Tabela Exaustiva (37 campos exatos)
Toda métrica em `dataclasses.fields(RunMetrics)` pertence a exatamente **uma** das 4 classes abaixo (garantido por teste unitário sobre `dataclasses.fields(RunMetrics)`):

| Direção | Campos de `RunMetrics` | Regra de regressão (`FAIL`) |
|---|---|---|
| `lower_is_better` | `tokens_input`, `tokens_output`, `tokens_total`, `tokens_reasoning`, `tokens_cache_read`, `active_tokens`, `duration_ms`, `latency_p50_ms`, `latency_p95_ms`, `latency_p99_ms`, `cost_cents`, `tool_calls_total`, `tool_calls_failed`, `hook_denies`, `deny_rate`, `llm_calls`, `full_reads`, `explore_before_edit` | Razões (`deny_rate`): sempre `actual > expected + ratio_abs_tol` (`0.01`, inclusive quando `expected == 0`). Contagens/tokens/latência: se `expected > 0`, `actual > expected * (1 + tol/100)` (sem `small_count_slack` em `compare_golden`); se `expected == 0`, `actual > 0`. Queda `> 50%` marca `"suspicious_improvement": true`. |
| `higher_is_better` | `tool_call_success_rate`, `cache_hit_ratio`, `hints_delivered` | Razões (`tool_call_success_rate`, `cache_hit_ratio`): sempre `actual < expected - ratio_abs_tol` (`0.01`). Contagens (`hints_delivered`): se `expected > 0`, `actual < expected * (1 - tol/100)`. |
| `exact` | `status`, `single_slot_valid` | `actual != expected`. |
| `informational` | `run_id`, `trace_id`, `started_at`, `ended_at`, `hook_allows`, `read_calls`, `range_reads`, `token_efficiency`, `cpu_avg_percent`, `memory_peak_gb`, `gpu_peak_gb`, `hints_claimed`, `hints_search`, `hints_edit` | Nunca falha `compare_golden`; aparece em `diffs` se presente no golden, sempre com `"direction": "informational"`. |

- Todo item em `diffs` emite `"direction"` explicitamente.
- **Testes em `harness/tests/test_eval_pipeline.py`:**
  - Atualizar os 2 testes legados (`test_golden_comparison_detects_regression_over_10pct` e `test_single_run_golden_cli_detects_regression`) para provar que **redução de tokens passa (`PASS`)** e **aumento `> +10%` falha (`FAIL`)**.
  - Adicionar testes para: `llm_calls > 0` com `tokens == 0` -> `ci_gate FAIL`; `suspicious_improvement` para queda `> 50%`; `deny_rate` e `cache_hit_ratio` com `ratio_abs_tol = 0.01`; paridade `MUTATING_TOOLS` vs `hook_state.rs`; partição exata dos 37 campos de `RunMetrics`; e performance `< 1s` para 100 runs preservada.
- **CI Wiring (`mise.toml`):**
  - Adicionar `[tasks.test-harness]` rodando apenas os testes ativos do escopo (`uv run pytest harness/tests/test_eval_pipeline.py harness/tests/test_self_improve.py -q` em PR-B, adicionando `harness/tests/test_efficiency_eval.py` em PR-C) e incluí-lo em `[tasks.test-all].depends` (mantendo `[tasks.test-python]` intacto em `tests/` para não quebrar nos 11 testes legados obsoletos).

---

### 3.3 Camada 2B — Baseline Trifásico, Mediana `N >= 3` & `eval-efficiency` (PR-C)

#### A. Schema & Arquivo Versionado (`schemas/efficiency_baseline.schema.json` + `harness/golden/alti_efficiency_baseline.json`)
- Adicionar `jsonschema>=4.22.0` ao grupo `dev` do `pyproject.toml` da raiz (+ `uv.lock`) para validação Draft 2020-12 no ambiente `uv` da raiz.
- Schema JSON Draft 2020-12 (`additionalProperties: false`) validando:
  - `version`: `1`
  - `provenance`: `{ "report": ".storage/reports/pr2-treesitter-hints-ab-report.md", "harness_commit": "01694d0", "target_repo": "alti", "base_commit": "4f9f1a6", "model": "opencode/hy4-flash-free", "task_id": "aging_buckets" }`
  - `policy`: `{ "min_runs": 3, "aggregation": "median", "tolerance_pct": 10.0, "ratio_abs_tol": 0.01, "cache_eviction_floor": 0.95, "small_count_slack": 2, "gate_mode": "advisory_until_n3_arms", "ratchet_rebase": "manual_owner_only" }`
  - `arms`: `no_harness`, `pre_pr2`, `current_ratchet` — cada braço traz `"runs": 1`, `"source": { "run_id": "...", "note": "..." }` e **usa `null` para campos ausentes** (ex.: `pre_pr2.explore_before_edit: null`, nunca `0` e nunca deserializado como `RunMetrics(**arm)`):
    - `no_harness` (`alti-pr2-nohkit`, `runs: 1`): `active_tokens: 160777`, `tokens_input: 133108`, `tokens_output: 11832`, `tokens_reasoning: 15837`, `tokens_cache_read: 4990976`, `cache_hit_ratio: 0.9740`, `duration_ms: 574200`, `llm_calls: 58`, `tool_calls_total: 91`, `explore_before_edit: 43`, `full_reads: 12`, `range_reads: 17`, `hints_claimed: 0`, `hints_delivered: 0`, `status: "PASS"`, `single_slot_valid: true`
    - `pre_pr2` (`alti-complex-hkit`, `runs: 1`): `active_tokens: 160266`, `tokens_input: 133124`, `tokens_output: 12026`, `tokens_reasoning: 15116`, `tokens_cache_read: 5846016`, `cache_hit_ratio: 0.9777`, `duration_ms: 495900`, `llm_calls: 70`, `tool_calls_total: 79`, `explore_before_edit: null`, `full_reads: 12`, `range_reads: 16`, `hints_claimed: 0`, `hints_delivered: 0`, `status: "PASS"`, `single_slot_valid: true`
    - `current_ratchet` (`alti-pr2-hkit-v3`, `runs: 1`): `active_tokens: 129414`, `tokens_input: 106016`, `tokens_output: 10796`, `tokens_reasoning: 12602`, `tokens_cache_read: 3137792`, `cache_hit_ratio: 0.9673`, `duration_ms: 405600`, `llm_calls: 44`, `tool_calls_total: 65`, `explore_before_edit: 23`, `full_reads: 10`, `range_reads: 12`, `hints_claimed: 6`, `hints_delivered: 6`, `hints_search: 1`, `hints_edit: 5`, `status: "PASS"`, `single_slot_valid: true`

#### B. `harness/efficiency_eval.py` (Obrigatório) & `harness/ab_test.py`
1. **Agregação genérica & mediana:**
   - Refatorar `average_metrics` em `ab_test.py` para iterar sobre `dataclasses.fields(RunMetrics)` e usar `recompute_derived_metrics` (`eval.py`) em `run_single_task` e `create_golden_baseline`.
   - Implementar `median_metrics(runs: list[RunMetrics]) -> RunMetrics` em `efficiency_eval.py`:
     - Recomenda `N` ímpar (`>= 3`); `status = "PASS"` sse todos os runs forem `PASS` (caso contrário `"MIXED"`/`"FAIL"`); booleanos via `all()`; campos derivados recalculados por run antes da mediana.
2. **Ingestão primária de `opencode session export` + cross-check OTLP:**
   - Implementar `metrics_from_opencode_export(export_data, trace_metrics=None, hint_warnings_data=None) -> RunMetrics`:
     - Fonte primária para o gate trifásico (mesma origem dos braços do baseline).
     - `hints_claimed` vem dos spans OTLP (`trace_metrics.hints_claimed` quando presente); `hint_warnings_data` (filtrado por `session_id` e **excluindo chaves `hotspot|`**) atua apenas como cross-check informativo. `hint_delivery_gaps = max(0, hints_claimed - hints_delivered)`.
     - Fixture gravada em `harness/tests/fixtures/` deve ser minimizada e redigida (sem prompts, código-fonte ou PII — apenas tokens, nomes de tools, `offset`/`limit` e IDs sintéticos), testando paridade `<= 1%` entre export e OTLP.
3. **Veredito Trifásico (`evaluate_efficiency_gate`):**
   - **Outlier de cache eviction:** cada run com `cache_hit_ratio < 0.95` é marcado (`cache_eviction_outlier = True`), mas **nunca descartado em silêncio**. A mediana é calculada sobre **todos** os runs: se `>= 2` de 3 runs forem flagged ou `median.cache_hit_ratio < 0.95`, o veredito é **`INCONCLUSIVE`** (exit `1`, sem promoção/rebase, relatório completo emitido).
   - **Invariantes do gate:**
     - `median.status == "PASS"`, `telemetry_complete(median)`, `median.single_slot_valid == True`, `median.hints_delivered >= 1` e `hint_delivery_gaps == 0`.
     - Contra `arms.no_harness`: quando `gate_mode == "advisory_until_n3_arms"`, registra deltas e warnings sem bloquear o exit code; quando `gate_mode == "enforced"`, exige `median <= no_harness` em `active_tokens`, `duration_ms`, `tool_calls_total`, `explore_before_edit`.
     - Contra `arms.current_ratchet`: compara apenas chaves não-`null`, aplicando `small_count_slack: 2` (`max(exp * (1 + tol), exp + 2)`) apenas em `explore_before_edit` e `full_reads`, `ratio_abs_tol: 0.01` em razões, e **substituindo** a comparação one-sided de `hints_delivered` (6 no ratchet) pelo piso duro `hints_delivered >= 1` (`hints_search`/`hints_edit` apenas informativos; `compare_golden` mantém `hints_delivered` em `higher_is_better`).
   - **Exit codes CLI:** `0` = `PASS`; `1` = `FAIL` ou `INCONCLUSIVE`; `2` = erro de configuração/schema/infra.
   - **Isolamento ao vivo:** modo live cria worktree descartável destacada do `alti @ 4f9f1a6` e remove ao finalizar; modo offline `--evaluate-runs-dir` permite testar o pipeline completo determinísticamente.
   - **Rebase do baseline:** apenas manual pelo owner (`--print-rebase-patch` apenas imprime sugestão quando mediana `N >= 3` vence `current_ratchet` sem outliers).
4. **Task em `mise.toml`:**
   - `[tasks."eval-efficiency"]` invocando `uv run python harness/efficiency_eval.py ...` (fora de `hkit verify` e `ci-gate`).

---

## 4. Plano de Verificação por Entrega

- **PR-A:** `cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` + `mise run test-adapters` + `wc -l adapters/opencode_plugin.ts crates/hkit-cli/src/codeintel.rs` (`<= 750L`).
- **PR-B:** `mise run test-harness` + `mise run test-python` + `mise run ci-gate` + `wc -l harness/eval.py` (`<= 750L`).
- **PR-C:** `mise run test-harness` (inclui `test_efficiency_eval.py`, cobrindo `PASS`, `FAIL` por regressão, `INCONCLUSIVE` por cache eviction `>= 2/3`, paridade export vs OTLP `<= 1%`, validação Draft 2020-12 com `jsonschema`) + `wc -l harness/ab_test.py harness/efficiency_eval.py` (`<= 750L`).
- **Final:** `hkit doctor --repo . && hkit verify --diff --ratchet --layer all && hkit hook stop`.
