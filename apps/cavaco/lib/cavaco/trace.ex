defmodule Cavaco.Trace do
  @moduledoc "W3C traceparent parse/generate and span struct."

  @spec new_trace_id() :: String.t()
  def new_trace_id do
    16 |> :crypto.strong_rand_bytes() |> Base.encode16(case: :lower)
  end

  @spec new_span_id() :: String.t()
  def new_span_id do
    8 |> :crypto.strong_rand_bytes() |> Base.encode16(case: :lower)
  end

  @spec generate_traceparent(String.t(), String.t()) :: String.t()
  def generate_traceparent(trace_id, span_id) do
    "00-#{trace_id}-#{span_id}-01"
  end

  @spec parse_traceparent(String.t()) :: {:ok, map()} | {:error, term()}
  def parse_traceparent(tp) when is_binary(tp) do
    case String.split(tp, "-") do
      [version, trace_id, span_id, flags] ->
        {:ok, %{version: version, trace_id: trace_id, span_id: span_id, flags: flags}}

      _ ->
        {:error, :invalid_traceparent}
    end
  end

  def parse_traceparent(_), do: {:error, :invalid_traceparent}

  @spec span(map()) :: map()
  def span(attrs) when is_map(attrs) do
    %{
      trace_id: Map.get(attrs, :trace_id) || Map.get(attrs, "trace_id") || new_trace_id(),
      span_id: Map.get(attrs, :span_id) || Map.get(attrs, "span_id") || new_span_id(),
      parent: Map.get(attrs, :parent) || Map.get(attrs, "parent"),
      name: Map.get(attrs, :name) || Map.get(attrs, "name"),
      status: Map.get(attrs, :status) || Map.get(attrs, "status") || :ok,
      start: Map.get(attrs, :start) || System.system_time(:millisecond),
      attributes: Map.get(attrs, :attributes) || %{}
    }
  end
end
