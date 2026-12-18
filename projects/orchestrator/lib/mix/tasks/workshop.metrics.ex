defmodule Mix.Tasks.Workshop.Metrics do
  @moduledoc "mix workshop.metrics [--json] [--db <path>] [--trace-dir <path>]"
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Print metric rollup from event log and traces"
  alias Workshop.Metrics.Projection
  alias Workshop.State.EventLog
  @impl Mix.Task
  def run(args) do
    {opts, _, _} =
      OptionParser.parse(args, strict: [json: :boolean, db: :string, trace_dir: :string])

    db = Keyword.get(opts, :db, ".storage/orchestrator/state.db")
    dir = Keyword.get(opts, :trace_dir, ".storage/orchestrator/traces")
    as_json = Keyword.get(opts, :json, false)

    case read_events(db) do
      {:ok, e} ->
        spans = read_spans(dir)
        m = Projection.compute(e, spans)
        if as_json, do: IO.puts(JSON.encode!(m)), else: print_table(m)

      {:error, r} ->
        Mix.raise("read events failed: #{inspect(r)}")
    end
  end

  defp read_events(db) do
    {:ok, _} = EventLog.start_link(db_path: db, name: :metrics_log)

    case EventLog.read_all(0, :metrics_log) do
      {:ok, e} ->
        GenServer.stop(:metrics_log)
        {:ok, e}

      {:error, r} ->
        GenServer.stop(:metrics_log)
        {:error, r}
    end
  end

  defp read_spans(d) do
    case File.ls(d) do
      {:ok, fs} ->
        Enum.flat_map(fs, fn f ->
          case File.read(Path.join(d, f)) do
            {:ok, c} -> parse_spans(c)
            _ -> []
          end
        end)

      _ ->
        []
    end
  end

  defp parse_spans(j) do
    case JSON.decode(j) do
      {:ok, %{"resourceSpans" => rs}} ->
        Enum.flat_map(rs, fn r ->
          Enum.flat_map(r["scopeSpans"], & &1["spans"]) |> Enum.map(&to_span/1)
        end)

      _ ->
        []
    end
  end

  defp to_span(%{
         "name" => n,
         "traceId" => tid,
         "spanId" => sid,
         "parentSpanId" => pid,
         "startTimeUnixNano" => sn,
         "endTimeUnixNano" => en,
         "attributes" => attrs,
         "status" => %{"code" => sc},
         "links" => links
       }) do
    %{
      "name" => n,
      "trace_id" => tid,
      "span_id" => sid,
      "parent_span_id" => pid,
      "start_time_ns" => String.to_integer(sn),
      "end_time_ns" => String.to_integer(en),
      "attributes" => Enum.into(attrs, %{}, fn %{"key" => k, "value" => v} -> {k, otel(v)} end),
      "status" =>
        case sc do
          1 -> :ok
          2 -> :error
          _ -> :unset
        end,
      "links" => Enum.map(links, &%{"trace_id" => &1["traceId"], "span_id" => &1["spanId"]}),
      "_dropped_count" => 0
    }
  end

  defp otel(%{"stringValue" => v}), do: v
  defp otel(%{"intValue" => v}), do: String.to_integer(v)
  defp otel(%{"doubleValue" => v}), do: v
  defp otel(%{"boolValue" => v}), do: v
  defp otel(%{"arrayValue" => %{"values" => vs}}), do: Enum.map(vs, &otel/1)
  defp otel(_), do: nil

  defp print_table(m) do
    IO.puts("Metric Rollup\n" <> String.duplicate("=", 100))

    IO.puts(
      :io_lib.fwrite("%-35s %-12s %-10s %-10s %-10s %s~n", [
        "Name",
        "Value",
        "Num",
        "Den",
        "Coverage",
        "Src Digest"
      ])
    )

    IO.puts(String.duplicate("-", 100))

    Enum.each(m, fn x ->
      v =
        case x["value"] do
          :insufficient_data -> "insufficient"
          f when is_float(f) -> :erlang.float_to_binary(f, [{:decimals, 4}])
          y -> to_string(y)
        end

      cov = :erlang.float_to_binary(x["coverage"] * 100, [{:decimals, 1}]) <> "%"

      IO.puts(
        :io_lib.fwrite("%-35s %-12s %-10s %-10s %-10s %s~n", [
          String.slice(x["name"], 0, 34),
          v,
          to_string(x["numerator"]),
          to_string(x["denominator"]),
          cov,
          x["source_digest"]
        ])
      )
    end)
  end
end
