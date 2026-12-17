defmodule Workshop.Metrics.Dictionary do
  @moduledoc """
  Authoritative metric dictionary per SPEC-H63 §4.
  Each metric: name, unit, numerator, denominator, source, coverage_rule, owner, guardrail, definition_version.
  """

  @type metric_definition :: %{
          name: String.t(),
          unit: String.t(),
          numerator: String.t(),
          denominator: String.t(),
          source: String.t(),
          coverage_rule: float(),
          owner: String.t(),
          guardrail: String.t(),
          definition_version: String.t()
        }

  @spec all() :: [metric_definition()]
  def all do
    [
      # Workshop/orchestrator tools
      %{
        name: "lost_ack_events",
        unit: "ratio",
        numerator: "events acknowledged before crash but absent after restart",
        denominator: "events acknowledged before crash",
        source: "event_log",
        coverage_rule: 1.0,
        owner: "orchestrator",
        guardrail: "must be 0",
        definition_version: "1.0.0"
      },
      %{
        name: "capability_receipt_coverage",
        unit: "ratio",
        numerator: "capability effects with valid receipt",
        denominator: "total capability effects",
        source: "event_log:capability.called",
        coverage_rule: 1.0,
        owner: "orchestrator",
        guardrail: "must be 1.0 (100%)",
        definition_version: "1.0.0"
      },
      %{
        name: "escalation_packet_completeness",
        unit: "ratio",
        numerator: "escalation packets with all required fields present",
        denominator: "total escalation packets opened",
        source: "event_log:escalation.opened",
        coverage_rule: 1.0,
        owner: "orchestrator",
        guardrail: "must be 1.0 (100%)",
        definition_version: "1.0.0"
      },

      # ADLC / process outcomes
      %{
        name: "task_success_rate",
        unit: "ratio",
        numerator: "tasks reaching done with valid receipt",
        denominator: "tasks reaching terminal state (done/failed/closed)",
        source: "event_log:task state transitions",
        coverage_rule: 0.95,
        owner: "orchestrator",
        guardrail: "separate from span_ok_rate; report cancelled separately",
        definition_version: "1.0.0"
      },
      %{
        name: "span_ok_rate",
        unit: "ratio",
        numerator: "spans with status ok",
        denominator: "total expected spans for the attempt",
        source: "trace:OTLP spans",
        coverage_rule: 0.95,
        owner: "orchestrator",
        guardrail: "diagnostic only; does not replace task_success_rate",
        definition_version: "1.0.0"
      },
      %{
        name: "trace_coverage",
        unit: "ratio",
        numerator: "runs with root span",
        denominator: "total runs",
        source: "trace:OTLP spans",
        coverage_rule: 0.95,
        owner: "orchestrator",
        guardrail: "≥95% (all failures/escalations 100%; W1 success 100%)",
        definition_version: "1.0.0"
      },
      %{
        name: "span_completeness",
        unit: "ratio",
        numerator: "expected spans present",
        denominator: "expected spans for supported hosts",
        source: "trace:OTLP spans",
        coverage_rule: 1.0,
        owner: "orchestrator",
        guardrail: "100% for supported hosts; missing spans fail-closed for promoting metrics",
        definition_version: "1.0.0"
      },
      %{
        name: "time_to_first_signal_p95",
        unit: "milliseconds",
        numerator: "p95 of (edit.applied to first signal.emitted)",
        denominator: "N/A (percentile)",
        source: "event_log:edit.applied, signal.emitted",
        coverage_rule: 0.95,
        owner: "orchestrator",
        guardrail: "fast signal; watch/hot-reload is dev aid, never acceptance evidence",
        definition_version: "1.0.0"
      },
      %{
        name: "verified_change_rate",
        unit: "ratio",
        numerator: "merged PRs with valid PASS receipt bound to commit",
        denominator: "merged PRs",
        source: "git + receipts",
        coverage_rule: 1.0,
        owner: "orchestrator",
        guardrail: "must be 100% for workspace-controlled merges",
        definition_version: "1.0.0"
      },
      %{
        name: "code_mode_tokens_ratio",
        unit: "ratio",
        numerator: "tokens used in code mode per verified task",
        denominator: "tokens used in single-call baseline per verified task",
        source: "llm.call spans + receipts",
        coverage_rule: 0.95,
        owner: "orchestrator",
        guardrail: "keep code mode only if median ≤ 0.70× and success within −5 pp",
        definition_version: "1.0.0"
      }
    ]
  end

  @spec get(String.t()) :: metric_definition() | nil
  def get(name) do
    Enum.find(all(), &(&1.name == name))
  end

  @spec coverage_rule(String.t()) :: float()
  def coverage_rule(name) do
    case get(name) do
      nil -> 0.95
      metric -> metric.coverage_rule
    end
  end

  @spec definition_version(String.t()) :: String.t()
  def definition_version(name) do
    case get(name) do
      nil -> "unknown"
      metric -> metric.definition_version
    end
  end
end
