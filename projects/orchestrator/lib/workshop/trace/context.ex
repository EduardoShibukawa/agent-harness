defmodule Workshop.Trace.Context do
  @moduledoc "W3C trace context for workshop task attempts."

  @type trace_id :: String.t()
  @type span_id :: String.t()
  @type traceparent :: String.t()
  @type tracestate :: String.t()

  @doc "Generates a new trace context for a task attempt."
  @spec new() :: %{trace_id: trace_id, span_id: span_id, traceparent: traceparent}
  def new do
    trace_id = generate_trace_id()
    span_id = generate_span_id()
    %{trace_id: trace_id, span_id: span_id, traceparent: "00-#{trace_id}-#{span_id}-01"}
  end

  @doc "Parses a W3C traceparent header."
  @spec parse(traceparent()) ::
          {:ok, %{trace_id: trace_id, span_id: span_id, version: String.t(), flags: String.t()}}
          | {:error, String.t()}
  def parse(tp) do
    case String.split(tp, "-") do
      [ver, tid, sid, flg] when byte_size(ver) == 2 ->
        if valid_hex?(tid, 32) and valid_hex?(sid, 16) and valid_hex?(flg, 2) do
          {:ok, %{trace_id: tid, span_id: sid, version: ver, flags: flg}}
        else
          {:error, "invalid hex length"}
        end

      _ ->
        {:error, "malformed traceparent"}
    end
  end

  @doc "Creates a span link to a previous attempt."
  @spec link_previous(trace_id(), span_id()) :: %{trace_id: trace_id, span_id: span_id}
  def link_previous(tid, sid), do: %{trace_id: tid, span_id: sid}

  @doc "Returns TRACEPARENT/TRACESTATE env pairs for a Port."
  @spec env(traceparent()) :: [%{required: String.t(), optional: String.t()}]
  def env(tp) do
    ts =
      Enum.filter(
        [
          {"orcaagent", System.get_env("ORCA_AGENT")},
          {"orcawt", System.get_env("ORCA_WORKTREE")},
          {"orcarun", System.get_env("ORCA_RUN_ID")}
        ],
        fn {_, v} -> v != nil end
      )
      |> Enum.map(fn {k, v} -> "#{k}=#{v}" end)
      |> Enum.join(",")

    [%{"TRACEPARENT" => tp}, %{"TRACESTATE" => ts}]
  end

  @doc "Generates a new span ID (16 hex chars)."
  @spec generate_span_id() :: span_id()
  def generate_span_id, do: :crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)

  defp generate_trace_id, do: :crypto.strong_rand_bytes(16) |> Base.encode16(case: :lower)
  defp valid_hex?(s, n), do: String.match?(s, ~r/^[0-9a-f]{#{n}}$/)
end
