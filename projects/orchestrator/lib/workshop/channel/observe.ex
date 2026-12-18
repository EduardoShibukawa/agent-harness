defmodule Workshop.Channel.Observe do
  @moduledoc "Pure workshop.channel span and event helpers (SPEC-H67 §4.7)."

  alias Workshop.Trace.Span

  @span_name "workshop.channel"
  @job_keys [:job_kind, :requester_role, :queue_depth, :payload_hash]

  @doc "Starts the channel span, parented to trace, with allowlisted job attributes only."
  @spec start(map(), map()) :: Span.span()
  def start(job, trace) do
    Span.start(
      name: @span_name,
      trace_id: Map.fetch!(trace, :trace_id),
      parent_span_id: Map.fetch!(trace, :span_id),
      attributes: job_attributes(job)
    )
  end

  @doc "Finishes the channel span; span status is :ok only for an ok outcome."
  @spec finish(Span.span(), map()) :: Span.span()
  def finish(span, outcome) do
    status = Map.get(outcome, :status, :ok)

    Span.finish(span,
      status: if(status in [:ok, "ok"], do: :ok, else: :error),
      attributes:
        drop_nils(%{
          "workshop.channel.status" => to_string(status),
          "workshop.channel.denial_reason" => Map.get(outcome, :denial_reason)
        })
    )
  end

  @doc "Child trace context so the job's sandbox span parents under this channel span."
  @spec child_context(Span.span()) :: %{
          trace_id: String.t(),
          parent_span_id: String.t(),
          traceparent: String.t()
        }
  def child_context(span) do
    %{
      trace_id: span.trace_id,
      parent_span_id: span.span_id,
      traceparent: "00-#{span.trace_id}-#{span.span_id}-01"
    }
  end

  @doc "Builds a channel.denied / channel.backpressure event with allowlisted keys only."
  @spec event_payload(map(), map()) :: %{String.t() => String.t() | map()}
  def event_payload(job, outcome) do
    type = if Map.get(outcome, :denial_reason), do: "channel.denied", else: "channel.backpressure"

    %{
      "type" => type,
      "payload" => Map.merge(job_attributes(job), outcome_attributes(outcome))
    }
  end

  defp job_attributes(job) do
    Map.new(@job_keys, fn key -> {"workshop.channel.#{key}", Map.get(job, key)} end)
    |> drop_nils()
  end

  defp outcome_attributes(outcome) do
    drop_nils(%{
      "workshop.channel.status" => to_string(Map.get(outcome, :status, :ok)),
      "workshop.channel.denial_reason" => Map.get(outcome, :denial_reason)
    })
  end

  defp drop_nils(attrs) do
    attrs
    |> Enum.reject(fn {_key, value} -> is_nil(value) end)
    |> Map.new()
  end
end
