defmodule Workshop.Metrics.Dictionary do
  @moduledoc "Authoritative metric dictionary per SPEC-H63 §4."
  @type metric :: %{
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
  @spec all() :: [metric()]
  def all do
    [
      m(
        "lost_ack_events",
        "ratio",
        "missing or duplicate version slots across all event streams",
        "total expected version slots (max version per stream)",
        "event_log",
        1.0,
        "orchestrator",
        "must be 0"
      ),
      m(
        "capability_receipt_coverage",
        "ratio",
        "capability effects with valid receipt",
        "total capability effects",
        "event_log:capability.called",
        1.0,
        "orchestrator",
        "must be 1.0 (100%)"
      ),
      m(
        "escalation_packet_completeness",
        "ratio",
        "escalation packets with all required fields present",
        "total escalation packets opened",
        "event_log:escalation.opened",
        1.0,
        "orchestrator",
        "must be 1.0 (100%)"
      ),
      m(
        "task_success_rate",
        "ratio",
        "tasks with attempt.finished result (success) / tasks with terminal attempt event (attempt.finished result/error, attempt.timed_out, task.closed)",
        "tasks with terminal attempt event",
        "event_log:attempt.finished, attempt.timed_out, task.closed",
        0.95,
        "orchestrator",
        "separate from span_ok_rate; report cancelled separately"
      ),
      m(
        "span_ok_rate",
        "ratio",
        "spans with status ok",
        "total expected spans for the attempt",
        "trace:OTLP spans",
        0.95,
        "orchestrator",
        "diagnostic only; does not replace task_success_rate"
      ),
      m(
        "trace_coverage",
        "ratio",
        "runs with root span",
        "total runs",
        "trace:OTLP spans",
        0.95,
        "orchestrator",
        "≥95% (all failures/escalations 100%; W1 success 100%)"
      ),
      m(
        "span_completeness",
        "ratio",
        "expected spans present",
        "expected spans for supported hosts",
        "trace:OTLP spans",
        1.0,
        "orchestrator",
        "100% for supported hosts; missing spans fail-closed"
      ),
      m(
        "time_to_first_signal_p95",
        "milliseconds",
        "p95 of (edit.applied to first signal.emitted)",
        "N/A (percentile)",
        "event_log:edit.applied, signal.emitted",
        0.95,
        "orchestrator",
        "fast signal; watch/hot-reload is dev aid, never acceptance evidence"
      ),
      m(
        "verified_change_rate",
        "ratio",
        "merged PRs with valid PASS receipt bound to commit",
        "merged PRs",
        "git + receipts",
        1.0,
        "orchestrator",
        "must be 100% for workspace-controlled merges"
      ),
      m(
        "code_mode_tokens_ratio",
        "ratio",
        "tokens used in code mode per verified task",
        "tokens in single-call baseline per verified task",
        "llm.call spans + receipts",
        0.95,
        "orchestrator",
        "keep only if median ≤ 0.70× and success within −5 pp"
      ),
      m(
        "channel_denied_count",
        "count",
        "channel.denied events",
        "N/A (count)",
        "event_log:channel.denied",
        1.0,
        "orchestrator",
        "must be 0 for valid requests; denials are explicit and recorded"
      ),
      m(
        "channel_p95_ms",
        "milliseconds",
        "p95 of channel.accepted to channel.result",
        "N/A (percentile)",
        "event_log:channel.accepted, channel.result",
        0.95,
        "orchestrator",
        "diagnostic only; host timeout 120s"
      ),
      m(
        "risk_classification_coverage",
        "ratio",
        "PRs classified with deterministic risk floor",
        "total PRs",
        "hkit risk --diff",
        0.95,
        "orchestrator",
        "unknown defaults to high; no unclassified PR"
      ),
      m(
        "review_independence_rate",
        "ratio",
        "reviews with reviewer different from implementer",
        "total reviews",
        "event_log:review.recorded",
        1.0,
        "orchestrator",
        "must be 1.0 (100%); reviewer never shares implementer session"
      ),
      m(
        "docs_drift_rate",
        "ratio",
        "changed docs with broken links, frontmatter or staleness findings",
        "changed docs",
        "docs_check",
        0.95,
        "orchestrator",
        "0 drift on changed docs"
      ),
      m(
        "specialized_agent_eval_coverage",
        "ratio",
        "lifecycle stage cards with a passing eval task",
        "required lifecycle stage evals",
        "eval:role_tasks.json",
        0.95,
        "orchestrator",
        "every stage card names an existing eval task"
      )
    ]
    |> Enum.map(fn {n, u, num, den, src, cov, own, gr} ->
      %{
        name: n,
        unit: u,
        numerator: num,
        denominator: den,
        source: src,
        coverage_rule: cov,
        owner: own,
        guardrail: gr,
        definition_version: "1.0.0"
      }
    end)
  end

  defp m(n, u, num, den, src, cov, own, gr), do: {n, u, num, den, src, cov, own, gr}
  @spec get(String.t()) :: metric() | nil
  def get(name), do: Enum.find(all(), &(&1.name == name))
  @spec coverage_rule(String.t()) :: float()
  def coverage_rule(name), do: (get(name) || %{coverage_rule: 0.95}).coverage_rule
  @spec definition_version(String.t()) :: String.t()
  def definition_version(name),
    do: (get(name) || %{definition_version: "unknown"}).definition_version
end
