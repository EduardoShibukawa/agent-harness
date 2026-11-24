# SPEC: Dream Loop Observability & Telemetry

> **Status (2026-11 audit):** the Rust `hkit run` wrapper now records root
> `agent.task` `startTimeUnixNano`/`endTimeUnixNano` around `cmd.status()` and
> resolves the model from `--model`/`-m`/`ORCA_AGENT_MODEL`; `verify`/`ptop`
> spans now carry a schema-valid 16-hex `spanId`. This makes the dream-loop
> duration and model metrics below fully populated instead of best-effort.

## Overview
Complete observability stack for the Dream Loop (dreamer → lucid → architect) self-improving agent system. Integrates with existing OTel Bronze → Silver → Gold Medallion pipeline.

---

## 1. Metrics Schema (Prometheus/OpenTelemetry)

### Loop-Level Metrics
```yaml
# Emitted per iteration by orchestrator
dream_loop_iteration_total{bot, result}          # Counter: iterations (result=success|fail|promoted|rejected)
dream_loop_iteration_duration_seconds{bot}       # Histogram: wall time per iteration
dream_loop_current_version{bot}                  # Gauge: current dreamer version
dream_loop_token_usage{bot, role}                # Counter: tokens per role (dreamer/lucid/architect)
dream_loop_cost_usd{bot, role}                   # Counter: estimated cost per role
```

### Role-Level Metrics
```yaml
# Per slice (worktree)
dream_slice_duration_seconds{bot, role, version}     # Histogram: dreamer/lucid/architect latency
dream_slice_token_usage{bot, role, version}          # Counter: input/output tokens
dream_slice_errors_total{bot, role, error_type}      # Counter: errors by type
dream_slice_worktree_created{bot, role, version}     # Gauge: worktree lifecycle
```

### Quality Metrics (from lucid verdict)
```yaml
dream_verdict_score{bot, case_id}              # Gauge: 0.0-1.0 semantic score
dream_verdict_pass{bot, case_id}               # Gauge: 0/1 pass/fail
dream_verdict_criteria{bot, criterion}         # Gauge: per-criterion score (semantic|factual|style|actionability)
dream_answer_key_cases_total{bot}              # Gauge: total cases in answer-key
dream_answer_key_coverage{bot}                 # Gauge: cases covered vs total conversations
```

### Architect Metrics
```yaml
dream_architect_changes_proposed{bot, change_type}   # Counter: type of change (rule|format|example|style)
dream_architect_changes_accepted{bot}                # Counter: human-approved changes
dream_architect_changes_rejected{bot}                # Counter: human-rejected changes
dream_architect_version_promoted{bot, version}       # Gauge: promoted version number
```

---

## 2. Trace Schema (OTel Spans)

### Root Span: `dream_loop.iteration`
```json
{
  "name": "dream_loop.iteration",
  "attributes": {
    "dream_loop.bot": "austin-gpt",
    "dream_loop.iteration": 3,
    "dream_loop.level": 2,
    "dream_loop.max_iters": 10,
    "dream_loop.token_budget": 500000,
    "dream_loop.result": "promoted"
  },
  "events": [
    {"name": "dreamer.started", "attributes": {"worktree": "ws-dreamer-v3"}},
    {"name": "dreamer.completed", "attributes": {"tokens": 2341, "duration_ms": 12400}},
    {"name": "lucid.started", "attributes": {"worktree": "ws-lucid-v3"}},
    {"name": "lucid.completed", "attributes": {"score": 0.87, "pass": true, "duration_ms": 8900}},
    {"name": "architect.started", "attributes": {"worktree": "ws-architect-v3"}},
    {"name": "architect.completed", "attributes": {"change_type": "style", "duration_ms": 4100}},
    {"name": "human_approval", "attributes": {"approved": true, "version": 4}},
    {"name": "promote.completed", "attributes": {"from_version": 3, "to_version": 4}}
  ]
}
```

### Child Spans per Role
| Span Name | Role | Key Attributes |
|-----------|------|----------------|
| `dreamer.generate` | dreamer | `bot`, `version`, `input_chars`, `output_chars`, `model`, `pool` |
| `lucid.evaluate` | lucid | `bot`, `version`, `cases_evaluated`, `pass_rate`, `avg_score`, `model`, `pool` |
| `architect.refine` | architect | `bot`, `base_version`, `change_type`, `failed_cases_count`, `model`, `pool` |

### Worktree Spans (auto from `hkit run`)
```json
{
  "name": "worktree.slice",
  "attributes": {
    "orca.worktree": "ws-dreamer-v3",
    "orca.agent": "dreamer",
    "dream_loop.bot": "austin-gpt",
    "dream_loop.iteration": 3,
    "dream_loop.role": "dreamer"
  }
}
```

---

## 3. Bronze → Silver → Gold Pipeline

### Bronze (Raw OTel Parquet)
```
.storage/medallion/bronze/
├── traces/date_hour=*/agent=dreamer/part-*.parquet
├── traces/date_hour=*/agent=lucid/part-*.parquet
├── traces/date_hour=*/agent=architect/part-*.parquet
├── metrics/date_hour=*/agent=*/part-*.parquet
└── logs/date_hour=*/agent=*/part-*.parquet
```

### Silver (Normalized, Session-Reconstructed)
```python
# data-ml/silver_etl.py additions
# New tables:
- dream_loop_iterations: iteration_id, bot, version, start_ts, end_ts, result, tokens_total, cost_usd
- dream_slice_runs: run_id, iteration_id, role, worktree, model, pool, tokens_in, tokens_out, duration_ms, error
- dream_verdicts: verdict_id, iteration_id, case_id, pass, score, rationale, criteria_scores_json
- dream_architect_changes: change_id, iteration_id, base_version, new_version, change_type, change_summary, approved
```

### Gold (Analytics-Ready)
```
.storage/medallion/gold/projects/agent-harness/
├── dream_loop_health.parquet        # Per bot: success_rate, avg_iterations, token_efficiency, cost_trend
├── dream_loop_quality.parquet       # Per bot/version: verdict_scores, criteria_breakdown, regression_detection
├── dream_loop_velocity.parquet      # Per bot: iterations_per_hour, human_approval_rate, time_to_promote
├── dream_answer_key_evolution.parquet # answer-key versions, cases_added, coverage_delta
└── dream_architect_effectiveness.parquet # change_type → score_improvement correlation
```

---

## 4. Dashboards (Grafana/JSON)

### Dashboard 1: Loop Health Overview
```json
{
  "title": "Dream Loop Health",
  "panels": [
    {"title": "Iteration Success Rate (7d)", "type": "stat", "query": "rate(dream_loop_iteration_total{result=\"success\"}[7d]) / rate(dream_loop_iteration_total[7d])"},
    {"title": "Avg Iterations to Pass", "type": "stat", "query": "avg(dream_loop_iterations_to_pass)"},
    {"title": "Token Efficiency (score/1k tokens)", "type": "timeseries", "query": "dream_verdict_score / (dream_loop_token_usage / 1000)"},
    {"title": "Cost per Successful Iteration", "type": "timeseries", "query": "dream_loop_cost_usd / dream_loop_iteration_total{result=\"success\"}"},
    {"title": "Human Approval Rate", "type": "stat", "query": "dream_architect_changes_accepted / (dream_architect_changes_accepted + dream_architect_changes_rejected)"}
  ]
}
```

### Dashboard 2: Quality Deep Dive
```json
{
  "title": "Dream Loop Quality",
  "panels": [
    {"title": "Verdict Score Trend", "type": "timeseries", "query": "dream_verdict_score by bot, version"},
    {"title": "Criteria Breakdown", "type": "heatmap", "query": "dream_verdict_criteria by criterion"},
    {"title": "Failed Cases by Tag", "type": "bar", "query": "count by tag (failed_cases)"},
    {"title": "Answer Key Coverage", "type": "gauge", "query": "dream_answer_key_coverage"},
    {"title": "Regression Detection", "type": "alert", "query": "dream_verduct_score{version} < dream_verdict_score{version-1} - 0.05"}
  ]
}
```

### Dashboard 3: Architect Effectiveness
```json
{
  "title": "Architect Effectiveness",
  "panels": [
    {"title": "Change Type Distribution", "type": "pie", "query": "dream_architect_changes_proposed by change_type"},
    {"title": "Score Delta by Change Type", "type": "bar", "query": "avg(score_after - score_before) by change_type"},
    {"title": "Approval Rate by Change Type", "type": "bar", "query": "accepted / (accepted + rejected) by change_type"},
    {"title": "Version Promotion Timeline", "type": "timeline", "query": "dream_architect_version_promoted"}
  ]
}
```

---

## 5. Alerting Rules (PrometheusRule)

```yaml
groups:
- name: dream-loop-alerts
  rules:
  # Loop stuck
  - alert: DreamLoopStuck
    expr: |
      time() - dream_loop_last_iteration_timestamp > 3600
    for: 10m
    labels:
      severity: warning
    annotations:
      summary: "Dream loop {{ $labels.bot }} stuck for 1h"

  # Quality regression
  - alert: DreamLoopQualityRegression
    expr: |
      dream_verdict_score < 0.7
    for: 5m
    labels:
      severity: critical
    annotations:
      summary: "Bot {{ $labels.bot }} score dropped below 0.7"

  # Token budget exceeded
  - alert: DreamLoopTokenBudgetExceeded
    expr: |
      dream_loop_token_usage > 500000
    for: 1m
    labels:
      severity: warning
    annotations:
      summary: "Bot {{ $labels.bot }} exceeded token budget"

  # Human approval bottleneck
  - alert: DreamLoopApprovalBottleneck
    expr: |
      rate(dream_architect_changes_proposed[1h]) > 10
      and
      rate(dream_architect_changes_accepted[1h]) < 2
    for: 30m
    labels:
      severity: info
    annotations:
      summary: "Many proposals pending human review for {{ $labels.bot }}"

  # Worktree creation failures
  - alert: DreamLoopWorktreeFailures
    expr: |
      rate(dream_slice_errors_total{error_type="worktree"}[5m]) > 0
    for: 2m
    labels:
      severity: critical
    annotations:
      summary: "Worktree creation failing for {{ $labels.bot }} {{ $labels.role }}"
```

---

## 6. CLI Observability Commands

```bash
# Real-time loop status
hkit dream-loop status --bot austin-gpt --repo .
# Output: iteration=3, version=4, score=0.87, tokens=42k/500k, cost=$0.03

# Quality report
hkit dream-loop quality --bot austin-gpt --repo . --since 7d
# Output: pass_rate, avg_score, criteria_breakdown, regression_alerts

# Architect effectiveness
hkit dream-loop architect-report --bot austin-gpt --repo .
# Output: change_types, score_deltas, approval_rates, recommendations

# Cost analysis
hkit dream-loop cost --bot austin-gpt --repo . --since 30d
# Output: total_cost, cost_per_iteration, cost_per_promotion, provider_breakdown

# Trace inspection
hkit dream-loop trace --bot austin-gpt --repo . --iteration 3
# Output: full OTel trace tree with spans, durations, errors
```

---

## 7. Implementation Tasks (New Slices)

### Slice 5: Metrics Emitter (Rust)
**Owner**: `crates/hkit-cli/src/dream_metrics.rs`
- Emits Prometheus metrics via `metrics` crate
- Pushes to OTel Collector (Prometheus exporter)
- Integrates with `orchestrate_bot.rs` loop

### Slice 6: Silver ETL Extensions (Python)
**Owner**: `data-ml/silver_dream_loop.py`
- Parses dream_loop spans from Bronze
- Reconstructs iteration sessions
- Emits Silver tables: `dream_loop_iterations`, `dream_slice_runs`, `dream_verdicts`, `dream_architect_changes`

### Slice 7: Gold ETL Extensions (Python)
**Owner**: `data-ml/gold_dream_loop.py`
- Aggregates Silver → Gold analytics tables
- Computes: health, quality, velocity, architect_effectiveness
- Regression detection (score delta vs previous version)

### Slice 8: CLI Observability Commands
**Owner**: `crates/hkit-cli/src/dream_observability.rs`
- `hkit dream-loop status/quality/architect-report/cost/trace`
- Reads Gold parquet via DuckDB
- Pretty tables + JSON output

### Slice 9: Grafana Dashboards
**Owner**: `observability/dashboards/dream-loop-*.json`
- 3 dashboards (Health, Quality, Architect)
- Importable via Grafana API

### Slice 10: Alerting Rules
**Owner**: `observability/alerts/dream-loop-rules.yaml`
- PrometheusRule CRD for Kubernetes
- Or standalone Prometheus rule file

---

## 8. Integration Points

| Component | Integration |
|-----------|-------------|
| `orchestrate_bot.rs` | Emits `dream_loop_iteration` root span + child spans per slice |
| `bootstrap.rs` | Creates bot with `metrics` config section |
| `verify_eval.rs` | Emits `dream_verdict_score` + `dream_verdict_pass` per case |
| `mine.rs` | Emits `dream_answer_key_cases_total` + `dream_answer_key_coverage` |
| OTel Collector | Receives spans/metrics → Bronze Parquet |
| Silver ETL | New `dream_loop` module in `silver_etl.py` |
| Gold ETL | New `dream_loop` module in `gold_etl.py` |
| `hkit verify --diff` | Includes dream_loop metrics in ratchet check |

---

## 9. Acceptance Criteria

1. **Metrics emitted**: All 4 metric categories (loop, role, quality, architect) visible in Prometheus
2. **Traces complete**: Full iteration trace with 3 child spans + events in Jaeger/Tempo
3. **Silver tables**: 4 new tables queryable via DuckDB with correct schema
4. **Gold tables**: 5 analytics tables with computed metrics
5. **Dashboards**: 3 Grafana dashboards load without errors
6. **Alerts**: 5 alert rules fire correctly in test scenarios
6. **CLI commands**: All 5 `hkit dream-loop` subcommands work and return data
7. **Fail-closed**: Missing telemetry = hard failure in `orchestrate_bot.rs`