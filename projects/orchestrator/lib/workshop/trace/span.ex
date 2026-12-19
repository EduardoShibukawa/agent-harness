defmodule Workshop.Trace.Span do
  @moduledoc "Span writer with attribute allowlist and OTLP JSON export."

  alias Workshop.Trace.Context

  @type span_status :: :ok | :error | :unset
  @type attr_key :: String.t()
  @type attr_val :: integer() | float() | boolean() | String.t() | [attr_val()]
  @type span :: %{
          name: String.t(),
          trace_id: Context.trace_id(),
          span_id: Context.span_id(),
          parent_span_id: Context.span_id() | nil,
          start_time_ns: non_neg_integer(),
          end_time_ns: non_neg_integer() | nil,
          attributes: %{attr_key() => attr_val()},
          status: span_status(),
          links: [%{trace_id: Context.trace_id(), span_id: Context.span_id()}],
          _dropped_count: non_neg_integer()
        }

  @allowlist_keys MapSet.new([
                    "workshop.intent_id",
                    "workshop.spec_id",
                    "workshop.autonomy_level",
                    "workshop.risk_class",
                    "workshop.repo",
                    "workshop.profile",
                    "workshop.task_id",
                    "workshop.agent.steps",
                    "workshop.agent.status",
                    "workshop.agent.model",
                    "workshop.agent.forced_final",
                    "workshop.agent.final_length",
                    "workshop.agent.error",
                    "workshop.agent.tool_calls",
                    "workshop.tool.arguments",
                    "workshop.tool.ok",
                    "workshop.tool.result_preview",
                    "workshop.epic_id",
                    "workshop.run_id",
                    "workshop.attempt",
                    "workshop.role",
                    "workshop.model",
                    "workshop.remainder_status",
                    "workshop.capability.name",
                    "workshop.capability.version",
                    "workshop.capability.scope",
                    "workshop.capability.status",
                    "workshop.capability.result_bytes",
                    "workshop.capability.artifact_hash",
                    "workshop.capability.receipt_hash",
                    "workshop.capability.idempotency_key",
                    "workshop.code_mode.runner",
                    "workshop.code_mode.script_hash",
                    "workshop.code_mode.capability_calls",
                    "workshop.code_mode.max_rss_mb",
                    "workshop.code_mode.wall_ms",
                    "workshop.code_mode.sandbox_profile",
                    "workshop.channel.job_kind",
                    "workshop.channel.status",
                    "workshop.channel.queue_depth",
                    "workshop.channel.payload_hash",
                    "workshop.channel.requester_role",
                    "workshop.channel.denial_reason",
                    "workshop.sandbox.profile",
                    "workshop.sandbox.cpu_ms",
                    "workshop.sandbox.memory_mb",
                    "workshop.sandbox.network",
                    "workshop.sandbox.denied_events",
                    "workshop.escalation.reason",
                    "workshop.escalation.risk_class",
                    "workshop.escalation.queue_depth",
                    "workshop.escalation.packet_hash",
                    "workshop.escalation.answer",
                    "workshop.escalation.time_to_answer_ms",
                    "workshop.dream.mode",
                    "workshop.dream.events_read",
                    "workshop.dream.proposals",
                    "workshop.dream.proposal_status",
                    "workshop.dream.token_cost",
                    "orca.run_id",
                    "orca.worktree",
                    "orca.agent",
                    "orca.dispatch_id",
                    "gen_ai.system",
                    "gen_ai.request.model",
                    "gen_ai.response.finish_reason",
                    "gen_ai.response.content_length",
                    "gen_ai.operation.name",
                    "gen_ai.provider.name",
                    "gen_ai.agent.name",
                    "gen_ai.agent.version",
                    "gen_ai.tool.name",
                    "gen_ai.evaluation.result",
                    "hkit.version",
                    "hkit.verdict",
                    "hkit.tests_run",
                    "hkit.tests_passed",
                    "hkit.tests_failed",
                    "hkit.receipt_hash",
                    "hkit.phase",
                    "hkit.tool.raw_name",
                    "code.function",
                    "code.namespace",
                    "resource.profile"
                  ])

  @doc "Starts a new span (kind is always :internal)."
  @spec start(keyword()) :: span()
  def start(opts) do
    name = Keyword.fetch!(opts, :name)
    trace_id = Keyword.fetch!(opts, :trace_id)
    validated = validate_attributes(Keyword.get(opts, :attributes, %{}))

    %{
      name: name,
      trace_id: trace_id,
      span_id: Context.generate_span_id(),
      parent_span_id: Keyword.get(opts, :parent_span_id),
      start_time_ns: Keyword.get(opts, :now_ns, System.system_time(:nanosecond)),
      end_time_ns: nil,
      attributes: validated.allowed,
      status: :unset,
      links: Keyword.get(opts, :links, []),
      _dropped_count: validated.dropped
    }
  end

  @doc "Finishes a span with optional end attributes and status."
  @spec finish(span(), keyword()) :: span()
  def finish(span, opts \\ []) do
    validated = validate_attributes(Keyword.get(opts, :attributes, %{}))

    %{
      span
      | end_time_ns: Keyword.get(opts, :now_ns, System.system_time(:nanosecond)),
        attributes: Map.merge(span.attributes, validated.allowed),
        status: Keyword.get(opts, :status, :ok),
        _dropped_count: span._dropped_count + validated.dropped
    }
  end

  @doc "Writes spans to OTLP JSON at path."
  @spec write_spans([span()], String.t()) :: {:ok, String.t()} | {:error, String.t()}
  def write_spans(spans, path) do
    with :ok <- File.mkdir_p(Path.dirname(path)),
         :ok <- File.write(path, to_otlp_json(spans)) do
      {:ok, path}
    else
      {:error, r} -> {:error, r}
    end
  end

  @doc "Converts spans to OTLP JSON."
  @spec to_otlp_json([span()]) :: String.t()
  def to_otlp_json(spans) do
    spans
    |> Enum.group_by(& &1.trace_id)
    |> Enum.map(fn {_tid, tspans} ->
      %{
        resource: %{attributes: [%{key: "service.name", value: %{stringValue: "workshop"}}]},
        scopeSpans: [
          %{
            scope: %{name: "workshop.trace", version: "0.1.0"},
            spans: Enum.map(tspans, &to_otlp_span/1)
          }
        ]
      }
    end)
    |> (&%{resourceSpans: &1}).()
    |> JSON.encode!()
  end

  @doc "Validates attributes against allowlist. Returns %{allowed: %{}, dropped: int}."
  @spec validate_attributes(%{attr_key() => attr_val()}, keyword()) :: %{
          allowed: %{attr_key() => attr_val()},
          dropped: non_neg_integer()
        }
  def validate_attributes(attrs, opts \\ []) do
    strict =
      Keyword.get(opts, :strict, Application.get_env(:workshop, :strict_trace_attributes, false))

    Enum.reduce(attrs, {%{}, 0}, fn {k, v}, {a, d} ->
      cond do
        not allowed?(k) ->
          if(strict, do: raise(ArgumentError, "not in allowlist: #{k}"))
          {a, d + 1}

        is_binary(v) and byte_size(v) > 256 ->
          if(strict, do: raise(ArgumentError, "string value too long: #{k}"))
          {a, d + 1}

        true ->
          {Map.put(a, k, v), d}
      end
    end)
    |> (fn {a, d} -> %{allowed: a, dropped: d} end).()
  end

  defp to_otlp_span(s) do
    %{
      name: s.name,
      spanId: s.span_id,
      traceId: s.trace_id,
      parentSpanId: s.parent_span_id,
      kind: 1,
      startTimeUnixNano: int_to_string(s.start_time_ns),
      endTimeUnixNano: int_to_string(s.end_time_ns || s.start_time_ns),
      attributes: Enum.map(s.attributes, fn {k, v} -> attr_to_otel(k, v) end),
      status: %{code: status_to_otel(s.status)},
      links: Enum.map(s.links, fn l -> %{spanId: l.span_id, traceId: l.trace_id} end)
    }
  end

  defp status_to_otel(:unset), do: 0
  defp status_to_otel(:ok), do: 1
  defp status_to_otel(:error), do: 2

  defp attr_to_otel(k, v) when is_integer(v), do: %{key: k, value: %{intValue: int_to_string(v)}}
  defp attr_to_otel(k, v) when is_float(v), do: %{key: k, value: %{doubleValue: v}}
  defp attr_to_otel(k, v) when is_boolean(v), do: %{key: k, value: %{boolValue: v}}
  defp attr_to_otel(k, v) when is_binary(v), do: %{key: k, value: %{stringValue: v}}

  defp attr_to_otel(k, v) when is_list(v),
    do: %{key: k, value: %{arrayValue: %{values: Enum.map(v, &attr_val_otel/1)}}}

  defp attr_val_otel(v) when is_integer(v), do: %{intValue: int_to_string(v)}
  defp attr_val_otel(v) when is_float(v), do: %{doubleValue: v}
  defp attr_val_otel(v) when is_boolean(v), do: %{boolValue: v}
  defp attr_val_otel(v) when is_binary(v), do: %{stringValue: v}

  defp int_to_string(n) when is_integer(n), do: Integer.to_string(n)

  defp allowed?(k), do: k in @allowlist_keys
end
