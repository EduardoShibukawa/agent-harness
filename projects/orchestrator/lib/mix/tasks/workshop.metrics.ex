defmodule Mix.Tasks.Workshop.Metrics do
  @moduledoc """
  mix workshop.metrics [--json] [--db <path>] [--trace-dir <path>]
  Prints the metric rollup from the state DB + trace directory.
  """

  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Print metric rollup from event log and traces"

  alias Workshop.Metrics.Projection
  alias Workshop.State.EventLog

  @impl Mix.Task
  def run(args) do
    {opts, _rest, _invalid} =
      OptionParser.parse(args,
        strict: [
          json: :boolean,
          db: :string,
          "trace-dir": :string
        ]
      )

    db_path = Keyword.get(opts, :db, default_db_path())
    trace_dir = Keyword.get(opts, :"trace-dir", default_trace_dir())
    as_json = Keyword.get(opts, :json, false)

    case read_events(db_path) do
      {:ok, events} ->
        spans = read_spans(trace_dir)
        window = Projection.default_window(events)
        metrics = Projection.compute(events, spans, window: window)

        if as_json do
          IO.puts(JSON.encode!(metrics))
        else
          print_table(metrics)
        end

        :ok

      {:error, reason} ->
        Mix.raise("Failed to read events: #{inspect(reason)}")
    end
  end

  defp read_events(db_path) do
    case EventLog.start_link(db_path: db_path, name: :metrics_event_log) do
      {:ok, _pid} ->
        case EventLog.read_all(0, :metrics_event_log) do
          {:ok, events} ->
            GenServer.stop(:metrics_event_log)
            {:ok, events}

          {:error, reason} ->
            GenServer.stop(:metrics_event_log)
            {:error, reason}
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp read_spans(trace_dir) do
    case File.ls(trace_dir) do
      {:ok, files} ->
        Enum.flat_map(files, fn file ->
          path = Path.join([trace_dir, file])

          case File.read(path) do
            {:ok, content} ->
              case JSON.decode(content) do
                {:ok, %{"resourceSpans" => resource_spans}} ->
                  Enum.flat_map(resource_spans, fn rs ->
                    rs["scopeSpans"]
                    |> Enum.flat_map(& &1["spans"])
                    |> Enum.map(&span_from_otlp/1)
                  end)

                _ ->
                  []
              end

            {:error, _} ->
              []
          end
        end)

      {:error, _} ->
        []
    end
  end

  defp span_from_otlp(%{
         "name" => name,
         "traceId" => trace_id,
         "spanId" => span_id,
         "parentSpanId" => parent_span_id,
         "startTimeUnixNano" => start_ns,
         "endTimeUnixNano" => end_ns,
         "attributes" => attrs,
         "status" => %{"code" => status_code},
         "links" => links
       }) do
    status =
      case status_code do
        1 -> :ok
        2 -> :error
        _ -> :unset
      end

    attributes =
      Enum.reduce(attrs, %{}, fn %{"key" => k, "value" => v}, acc ->
        Map.put(acc, k, otel_value_to_elixir(v))
      end)

    %{
      name: name,
      trace_id: trace_id,
      span_id: span_id,
      parent_span_id: parent_span_id,
      start_time_ns: String.to_integer(start_ns),
      end_time_ns: String.to_integer(end_ns),
      attributes: attributes,
      status: status,
      links: Enum.map(links, fn l -> %{trace_id: l["traceId"], span_id: l["spanId"]} end),
      _dropped_count: 0
    }
  end

  defp otel_value_to_elixir(%{"stringValue" => v}), do: v
  defp otel_value_to_elixir(%{"intValue" => v}), do: String.to_integer(v)
  defp otel_value_to_elixir(%{"doubleValue" => v}), do: v
  defp otel_value_to_elixir(%{"boolValue" => v}), do: v

  defp otel_value_to_elixir(%{"arrayValue" => %{"values" => vals}}),
    do: Enum.map(vals, &otel_value_to_elixir/1)

  defp otel_value_to_elixir(_), do: nil

  defp print_table(metrics) do
    IO.puts("Metric Rollup")
    IO.puts(String.duplicate("=", 100))

    IO.puts(
      sprintf(
        "%-35s %-12s %-10s %-10s %-10s %s",
        ["Name", "Value", "Num", "Den", "Coverage", "Source Digest"]
      )
    )

    IO.puts(String.duplicate("-", 100))

    Enum.each(metrics, fn m ->
      value_str =
        case m.value do
          :insufficient_data -> "insufficient"
          v when is_float(v) -> :erlang.float_to_binary(v, [{:decimals, 4}])
          v -> to_string(v)
        end

      num_str = to_string(m.numerator)
      den_str = to_string(m.denominator)
      cov_str = :erlang.float_to_binary(m.coverage * 100, [{:decimals, 1}]) <> "%"

      IO.puts(
        sprintf(
          "%-35s %-12s %-10s %-10s %-10s %s",
          [String.slice(m.name, 0, 34), value_str, num_str, den_str, cov_str, m.source_digest]
        )
      )
    end)
  end

  defp sprintf(fmt, args) do
    :io_lib.format(fmt, args) |> :lists.flatten()
  end

  defp default_db_path do
    ".storage/orchestrator/state.db"
  end

  defp default_trace_dir do
    ".storage/orchestrator/traces"
  end
end
