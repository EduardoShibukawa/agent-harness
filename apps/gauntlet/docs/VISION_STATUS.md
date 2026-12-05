# Gauntlet — Vision Status

Mapeamento honesto do estado atual (`apps/gauntlet/`) frente à visão em `VISION.md` e `ROADMAP.md`.
Legenda: **Done** = implementado e coberto por teste/experimento; **Partial** = slice real, com limites; **Planned** = não implementado.

| Item da visão | Status | Evidência | Limitações |
|---|---|---|---|
| Loop build→verify→decide→fix determinístico | Done | `src/gauntlet/loop.py`, `tests/test_loop.py`, `experiments/run_experiment.py` GATE PASS | Builder/fix determinísticos nos evals; não cobre bugs semânticos arbitrários |
| Checks determinísticos como fonte de verdade | Done | `verifier.py`, `decision.py`, guardrails nos experimentos | Depende da qualidade dos checks declarados |
| Reviewers reais determinísticos (4 lentes) | Partial | `src/gauntlet/reviewers.py`, `tests/test_reviewers.py`, MVP2 dogfood GATE PASS | Heurístico/stdout; não é revisão LLM profunda |
| Adapter plugável para reviewer/plan LLM externo | Partial | `review_adapter.py`, `plan_adapter.py`, contrato documentado | Sem integração/provider real incluída; sem credenciais |
| Histórico por rodada e observabilidade | Done | `store.write_* round_number`, `rounds/round-N/*`, `summary.md`, `report --round`, `tests/test_store.py` | Replay completo não implementado |
| Self-eval por rodada (scorecard) | Done | `self_eval.py`, `self_eval.json`, `rounds/round-N/self_eval.json`, self-dogfood, `tests/test_recent_features.py`, flakiness/stability signals | Score heurístico, não qualidade semântica real; flakiness é sinalizado por histórico, não reexecutado |
| Memória local de runs e agregados | Partial | `memory.py`, `gauntlet memory`, ledger JSONL | JSONL simples sem indexação; sem redaction avançada além do padrão |
| Recomendação adaptativa por memória | Partial | `self_eval` inclui `memory_comparison`, `memory_recent_reasons`; auto mode usa pass rate por modo | Heurística simples; não ML; sensível a amostras pequenas |
| Seleção de formação/modo (single/loop/council_loop/auto) | Partial | `config.mode`, `_resolve_auto_mode`, `decision.mode_*`, testes/self-dogfood | Auto é heurística determinística; não considera custo real/flakiness |
| Plan/Council antes do build | Partial | `plan.py`, `planner.py`, `plan.json`, `council_loop` | Planner default determinístico; council multiagente real depende de adapter |
| Best-of-N com oráculo determinístico | Partial | `loop.py` best-of-n, `best_of_n.json`, `tests/test_mode_plan_best_of_n.py` | Oráculo simples (checks/rounds); sem custo/flakiness; opt-in |
| Isolamento best-of-N por workdir/worktree | Partial | `best_of_n.isolation=copy|worktree`, compat `isolated_workdir`, `best_of_n.json` registra isolation/cleanup/erros, `tests/test_recent_features.py`, vision_gaps GATE PASS | `worktree` usa `git worktree --detach` e limpa no finally; não é sandbox forte; falha fail-closed fora de git; copy ignora dirs pesados |
| Lanes/ownership planejado e enforcement | Partial | `config.lanes`, `lanes.json`, `LANE_OWNERSHIP_VIOLATION`, `experiments/vision_gaps` GATE PASS | Execução sequencial; sem execução paralela real; ownership por prefixo de path |
| Governança/políticas auditáveis | Partial | `policies.require_clean_scope`, `max_critical_findings`, `auto_merge=false`, `approval.json`, `gauntlet approve/reject` | Aprovação humana é workflow via CLI/artefato (não UI/bloqueio externo integrado); políticas de risco ainda básicas |
| Sem auto-merge | Done | `policies.auto_merge` fail-closed, artefatos/relatórios marcam `auto_merge=false` | Por design; não há integração de merge |
| Approval workflow acionável (artefato) | Partial | `approval.json` com `pending/approved/rejected`, `gauntlet approve/reject`, `--fail-on-pending-approval` em status/report/replay, `tests/test_recent_features.py`, vision_gaps GATE PASS | Artefato/CLI/CI gate, não bloqueio externo integrado nem aprovação em UI; sem auto-merge |
| Avaliação/dogfood auditável | Partial | `run_experiment.py`, `mvp2/run_dogfood.py`, `self_dogfood/run_self_dogfood.py`, `vision_gaps/run_experiment.py` | Tarefas pequenas/controladas; builders determinísticos; sem benchmark amplo |
| Lanes paralelas com worktree/sandbox real | Planned | — | Não implementado; requer isolamento/merge controlado |
| Replay/trace básico por rodada | Partial | `gauntlet replay --run-id --json`, timing por rodada/check em verify/decision, `tests`/`experiments/vision_gaps` GATE PASS | Timeline básica por rodada (checks/reviews/decisão/self-eval/patch summary/timing); não é replay interativo completo nem trace distribuído |
| Custo plugável/determinístico | Partial | `cost.command` (JSON/número), `cost.json` com origem `command|reported|injected`, vision_gaps GATE PASS | Sem medição real de provider/tokens; comando é plugável e deve ser determinístico/confiável |
| Aprendizado seguro entre runs | Partial | memória local + heurísticas | Sem auto-promoção de mudanças; sem modelo de aprendizado robusto |
