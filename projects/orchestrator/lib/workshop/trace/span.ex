defmodule Workshop.Trace.Span do
  @moduledoc """
  Span writer with attribute allowlist and OTLP JSON export.

  Spans carry only metadata (IDs, counts, timing, tokens, statuses, hashes,
  repo-relative paths). Forbidden content (prompts, completions, stdout, stderr,
  env, code, absolute paths, secrets, PII, Bronze) is rejected in tests and
  dropped+counted in production.
  """

  alias Workshop.Trace.Context

  @type span_kind :: :internal | :client | :server | :producer | :consumer
  @type span_status :: :ok | :error | :unset

  @type attribute_key :: String.t()
  @type attribute_value ::
          integer()
          | float()
          | boolean()
          | String.t()
          | [attribute_value()]

  @type span :: %{
          name: String.t(),
          kind: span_kind(),
          trace_id: Context.trace_id(),
          span_id: Context.span_id(),
          parent_span_id: Context.span_id() | nil,
          start_time_ns: non_neg_integer(),
          end_time_ns: non_neg_integer() | nil,
          attributes: %{attribute_key() => attribute_value()},
          status: span_status(),
          links: [%{trace_id: Context.trace_id(), span_id: Context.span_id()}],
          events: [
            %{
              name: String.t(),
              timestamp_ns: non_neg_integer(),
              attributes: %{attribute_key() => attribute_value()}
            }
          ]
        }

  # Allowlist of permitted attribute keys (prefixes allowed via *_prefix)
  @allowlist_keys ~w[
    workshop.intent_id workshop.spec_id workshop.autonomy_level workshop.risk_class
    workshop.repo workshop.profile workshop.task_id workshop.epic_id workshop.run_id
    workshop.attempt workshop.role workshop.model workshop.remainder_status
    workshop.capability.name workshop.capability.version workshop.capability.scope
    workshop.capability.status workshop.capability.result_bytes
    workshop.capability.artifact_hash workshop.capability.receipt_hash
    workshop.capability.idempotency_key
    workshop.code_mode.runner workshop.code_mode.script_hash
    workshop.code_mode.capability_calls workshop.code_mode.max_rss_mb
    workshop.code_mode.wall_ms workshop.code_mode.sandbox_profile
    workshop.sandbox.profile workshop.sandbox.cpu_ms workshop.sandbox.memory_mb
    workshop.sandbox.network workshop.sandbox.denied_events
    workshop.escalation.reason workshop.escalation.risk_class
    workshop.escalation.queue_depth workshop.escalation.packet_hash
    workshop.escalation.answer workshop.escalation.time_to_answer_ms
    workshop.dream.mode workshop.dream.events_read workshop.dream.proposals
    workshop.dream.proposal_status workshop.dream.token_cost
    orca.run_id orca.worktree orca.agent orca.dispatch_id
    gen_ai.system gen_ai.request.model gen_ai.operation.name
    gen_ai.provider.name gen_ai.agent.name gen_ai.agent.version
    gen_ai.tool.name gen_ai.evaluation.result
    hkit.version hkit.verdict hkit.tests_run hkit.tests_passed
    hkit.tests_failed hkit.receipt_hash hkit.phase hkit.tool.raw_name
    code.function code.namespace resource.profile
  ]

  @allowlist_prefixes ~w[
    workshop. orca. gen_ai. hkit. code. resource.
  ]

  # Forbidden keys that must never appear in spans
  @forbidden_keys ~w[
    prompt completion stdout stderr env code
    password token secret key api_key authorization
    home path absolute
  ]

  @forbidden_prefixes ~w[
    prompt. completion. stdout. stderr. env.
    secret. token. password. key. api_key. authorization.
  ]

  @doc """
  Starts a new span.

  Options:
  - `:name` - span name (required)
  - `:kind` - span kind (default `:internal`)
  - `:trace_id` - trace ID (required)
  - `:parent_span_id` - parent span ID (optional)
  - `:attributes` - initial attributes (default `%{}`)
  - `:links` - span links (default `[]`)
  - `:now_ns` - override start time (for testing)
  """
  @spec start(keyword()) :: span()
  def start(opts) do
    name = Keyword.fetch!(opts, :name)
    kind = Keyword.get(opts, :kind, :internal)
    trace_id = Keyword.fetch!(opts, :trace_id)
    parent_span_id = Keyword.get(opts, :parent_span_id)
    attributes = Keyword.get(opts, :attributes, %{})
    links = Keyword.get(opts, :links, [])
    now_ns = Keyword.get(opts, :now_ns, System.system_time(:nanosecond))

    span_id = Context.generate_span_id()

    validated_attributes = validate_attributes(attributes, raise_on_forbidden: false)

    %{
      name: name,
      kind: kind,
      trace_id: trace_id,
      span_id: span_id,
      parent_span_id: parent_span_id,
      start_time_ns: now_ns,
      end_time_ns: nil,
      attributes: validated_attributes.allowed,
      status: :unset,
      links: links,
      events: [],
      _dropped_count: validated_attributes.dropped_count
    }
  end

  @doc """
  Finishes a span with optional end attributes and status.

  Options:
  - `:attributes` - additional attributes to merge
  - `:status` - `:ok`, `:error`, or `:unset` (default `:ok`)
  - `:now_ns` - override end time (for testing)
  """
  @spec finish(span(), keyword()) :: span()
  def finish(span, opts \\ []) do
    attributes = Keyword.get(opts, :attributes, %{})
    status = Keyword.get(opts, :status, :ok)
    now_ns = Keyword.get(opts, :now_ns, System.system_time(:nanosecond))

    validated_attributes = validate_attributes(attributes, raise_on_forbidden: false)

    %{
      span
      | end_time_ns: now_ns,
        attributes: Map.merge(span.attributes, validated_attributes.allowed),
        status: status,
        _dropped_count: span._dropped_count + validated_attributes.dropped_count
    }
  end

  @doc """
  Adds an event to a span.
  """
  @spec add_event(span(), String.t(), %{attribute_key() => attribute_value()}, non_neg_integer()) ::
          span()
  def add_event(span, name, attributes, timestamp_ns \\ System.system_time(:nanosecond)) do
    validated_attributes = validate_attributes(attributes, raise_on_forbidden: false)

    event = %{
      name: name,
      timestamp_ns: timestamp_ns,
      attributes: validated_attributes.allowed
    }

    %{
      span
      | events: [event | span.events],
        _dropped_count: span._dropped_count + validated_attributes.dropped_count
    }
  end

  @doc """
  Sets an attribute on a span (validates against allowlist).
  """
  @spec put_attribute(span(), attribute_key(), attribute_value()) :: span()
  def put_attribute(span, key, value) do
    validated_attributes = validate_attributes(%{key => value}, raise_on_forbidden: false)

    %{
      span
      | attributes: Map.merge(span.attributes, validated_attributes.allowed),
        _dropped_count: span._dropped_count + validated_attributes.dropped_count
    }
  end

  @doc """
  Writes a list of spans to OTLP JSON at the given path.

  The path follows the convention:
  `.storage/orchestrator/traces/<intent>/<task>/<attempt>/trace.otlp.json`

  Returns `{:ok, path}` or `{:error, reason}`.
  """
  @spec write_spans([span()], String.t()) :: {:ok, String.t()} | {:error, String.t()}
  def write_spans(spans, base_path) do
    dir = Path.dirname(base_path)

    case File.mkdir_p(dir) do
      :ok -> :ok
      {:error, :eexist} -> :ok
      {:error, reason} -> {:error, "mkdir failed: #{inspect(reason)}"}
    end

    otlp_json = to_otlp_json(spans)

    case File.write(base_path, otlp_json) do
      :ok -> {:ok, base_path}
      {:error, reason} -> {:error, "write failed: #{inspect(reason)}"}
    end
  end

  @doc """
  Converts spans to OTLP JSON format.
  """
  @spec to_otlp_json([span()]) :: String.t()
  def to_otlp_json(spans) do
    resource_spans =
      Enum.group_by(spans, & &1.trace_id)
      |> Enum.map(fn {trace_id, trace_spans} ->
        scope_spans =
          Enum.group_by(trace_spans, & &1.name)
          |> Enum.map(fn {_name, name_spans} ->
            %{
              scope: %{name: "workshop.trace", version: "0.1.0"},
              spans: Enum.map(name_spans, &to_otlp_span/1)
            }
          end)

        %{
          resource: %{
            attributes: [
              %{key: "workshop.trace_id", value: %{stringValue: trace_id}},
              %{key: "service.name", value: %{stringValue: "workshop"}}
            ]
          },
          scopeSpans: scope_spans
        }
      end)

    %{"resourceSpans" => resource_spans}
    |> Jason.encode!()
    |> pretty_json()
  end

  @doc """
  Validates attributes against allowlist/forbidden lists.

  Returns `%{allowed: %{}, dropped_count: integer()}`.

  In test mode (when `:test_mode` is true or `Mix.env() == :test`), forbidden
  keys raise. In production, they are dropped and counted.
  """
  @spec validate_attributes(%{attribute_key() => attribute_value()}, keyword()) ::
          %{allowed: %{attribute_key() => attribute_value()}, dropped_count: non_neg_integer()}
  def validate_attributes(attrs, opts \\ []) do
    raise_on_forbidden = Keyword.get(opts, :raise_on_forbidden, Mix.env() == :test)
    test_mode = Keyword.get(opts, :test_mode, Mix.env() == :test)

    {allowed, dropped} =
      Enum.reduce(attrs, {%{}, 0}, fn {key, value}, {acc, count} ->
        cond do
          allowed?(key) ->
            {Map.put(acc, key, value), count}

          forbidden?(key) ->
            if raise_on_forbidden or test_mode do
              raise ArgumentError, "Forbidden attribute key: #{key}"
            else
              {acc, count + 1}
            end

          true ->
            if raise_on_forbidden or test_mode do
              raise ArgumentError, "Attribute key not in allowlist: #{key}"
            else
              {acc, count + 1}
            end
        end
      end)

    %{allowed: allowed, dropped_count: dropped}
  end

  # --- Private ---

  defp to_otlp_span(span) do
    %{
      name: span.name,
      spanId: span.span_id,
      traceId: span.trace_id,
      parentSpanId: span.parent_span_id,
      kind: span_kind_to_otel(span.kind),
      startTimeUnixNano: int_to_string(span.start_time_ns),
      endTimeUnixNano: int_to_string(span.end_time_ns || span.start_time_ns),
      attributes: Enum.map(span.attributes, fn {k, v} -> attribute_to_otel(k, v) end),
      status: %{code: status_to_otel(span.status)},
      links:
        Enum.map(span.links, fn link ->
          %{
            spanId: link.span_id,
            traceId: link.trace_id
          }
        end),
      events:
        Enum.map(span.events, fn event ->
          %{
            name: event.name,
            timeUnixNano: to_string(event.timestamp_ns),
            attributes: Enum.map(event.attributes, fn {k, v} -> attribute_to_otel(k, v) end)
          }
        end)
    }
  end

  # SPAN_KIND_INTERNAL
  defp span_kind_to_otel(:internal), do: 1
  # SPAN_KIND_CLIENT
  defp span_kind_to_otel(:client), do: 2
  # SPAN_KIND_SERVER
  defp span_kind_to_otel(:server), do: 3
  # SPAN_KIND_PRODUCER
  defp span_kind_to_otel(:producer), do: 4
  # SPAN_KIND_CONSUMER
  defp span_kind_to_otel(:consumer), do: 5

  # STATUS_CODE_UNSET
  defp status_to_otel(:unset), do: 0
  # STATUS_CODE_OK
  defp status_to_otel(:ok), do: 1
  # STATUS_CODE_ERROR
  defp status_to_otel(:error), do: 2

  defp attribute_to_otel(key, value) when is_integer(value) do
    %{key: key, value: %{intValue: int_to_string(value)}}
  end

  defp attribute_to_otel(key, value) when is_float(value) do
    %{key: key, value: %{doubleValue: value}}
  end

  defp attribute_to_otel(key, value) when is_boolean(value) do
    %{key: key, value: %{boolValue: value}}
  end

  defp attribute_to_otel(key, value) when is_binary(value) do
    %{key: key, value: %{stringValue: value}}
  end

  defp attribute_to_otel(key, value) when is_list(value) do
    %{key: key, value: %{arrayValue: %{values: Enum.map(value, &attribute_to_otel_value/1)}}}
  end

  defp attribute_to_otel_value(value) when is_integer(value) do
    %{intValue: int_to_string(value)}
  end

  defp attribute_to_otel_value(value) when is_float(value) do
    %{doubleValue: value}
  end

  defp attribute_to_otel_value(value) when is_boolean(value) do
    %{boolValue: value}
  end

  defp attribute_to_otel_value(value) when is_binary(value) do
    %{stringValue: value}
  end

  defp int_to_string(n) when is_integer(n), do: Integer.to_string(n)

  defp allowed?(key) do
    Enum.any?(@allowlist_keys, &(&1 == key)) or
      Enum.any?(@allowlist_prefixes, &String.starts_with?(key, &1))
  end

  defp forbidden?(key) do
    Enum.any?(@forbidden_keys, &(&1 == key)) or
      Enum.any?(@forbidden_prefixes, &String.starts_with?(key, &1))
  end

  defp pretty_json(json_str) do
    # Simple pretty print for readability
    json_str
    |> Jason.decode!()
    |> Jason.encode!(pretty: true)
  end
end
