defmodule Workshop.Trace.Context do
  @moduledoc """
  W3C trace context for workshop task attempts.

  One trace per task attempt. Retries get a new trace with a span link to the
  previous attempt. Context propagates via `TRACEPARENT`/`TRACESTATE` env vars.
  """

  # 32 hex chars
  @type trace_id :: String.t()
  # 16 hex chars
  @type span_id :: String.t()
  # "00-<trace_id>-<span_id>-01"
  @type traceparent :: String.t()
  @type tracestate :: String.t()

  @doc """
  Generates a new trace context for a task attempt.

  Returns `%{trace_id: trace_id, span_id: span_id, traceparent: traceparent}`.
  """
  @spec new() :: %{trace_id: trace_id, span_id: span_id, traceparent: traceparent}
  def new do
    trace_id = generate_trace_id()
    span_id = generate_span_id()
    traceparent = encode_traceparent(trace_id, span_id)

    %{trace_id: trace_id, span_id: span_id, traceparent: traceparent}
  end

  @doc """
  Generates a child span ID for the same trace.
  """
  @spec child_span(trace_id()) :: %{span_id: span_id, traceparent: traceparent}
  def child_span(trace_id) do
    span_id = generate_span_id()
    traceparent = encode_traceparent(trace_id, span_id)

    %{span_id: span_id, traceparent: traceparent}
  end

  @doc """
  Parses a W3C `traceparent` header.

  Returns `{:ok, %{trace_id: trace_id, span_id: span_id, version: version, flags: flags}}`
  or `{:error, reason}`.
  """
  @spec parse(traceparent()) ::
          {:ok, %{trace_id: trace_id, span_id: span_id, version: String.t(), flags: String.t()}}
          | {:error, String.t()}
  def parse(traceparent) do
    case String.split(traceparent, "-") do
      [version, trace_id, span_id, flags] when byte_size(version) == 2 ->
        if valid_hex?(trace_id, 32) and valid_hex?(span_id, 16) and valid_hex?(flags, 2) do
          {:ok, %{trace_id: trace_id, span_id: span_id, version: version, flags: flags}}
        else
          {:error, "invalid hex length"}
        end

      _ ->
        {:error, "malformed traceparent"}
    end
  end

  @doc """
  Encodes a trace_id and span_id into a W3C traceparent (version 00, flags 01).
  """
  @spec encode_traceparent(trace_id(), span_id()) :: traceparent()
  def encode_traceparent(trace_id, span_id) do
    "00-#{trace_id}-#{span_id}-01"
  end

  @doc """
  Creates a span link to a previous attempt for retry correlation.

  Returns `%{trace_id: previous_trace_id, span_id: previous_span_id}`.
  """
  @spec link_previous(trace_id(), span_id()) :: %{trace_id: trace_id, span_id: span_id}
  def link_previous(previous_trace_id, previous_span_id) do
    %{trace_id: previous_trace_id, span_id: previous_span_id}
  end

  @doc """
  Returns the `TRACEPARENT`/`TRACESTATE` env pairs for a Port.

  The `tracestate` carries `orcaagent`, `orcawt`, `orcarun` from the current process
  env if present, otherwise empty string.
  """
  @spec env(traceparent()) :: [%{key: String.t(), value: String.t()}]
  def env(traceparent) do
    tracestate =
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

    [
      %{"TRACEPARENT" => traceparent},
      %{"TRACESTATE" => tracestate}
    ]
  end

  @doc """
  Extracts trace_id and span_id from env vars if present.

  Returns `{:ok, %{trace_id: trace_id, span_id: span_id}}` or `:not_found`.
  """
  @spec extract_from_env() :: {:ok, %{trace_id: trace_id, span_id: span_id}} | :not_found
  def extract_from_env do
    case System.get_env("TRACEPARENT") do
      nil ->
        :not_found

      traceparent ->
        case parse(traceparent) do
          {:ok, %{trace_id: trace_id, span_id: span_id}} ->
            {:ok, %{trace_id: trace_id, span_id: span_id}}

          {:error, _} ->
            :not_found
        end
    end
  end

  @doc """
  Generates a new span ID (16 hex chars).
  """
  @spec generate_span_id() :: span_id()
  def generate_span_id do
    :crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)
  end

  # --- Private ---

  @spec generate_trace_id() :: trace_id()
  defp generate_trace_id do
    :crypto.strong_rand_bytes(16) |> Base.encode16(case: :lower)
  end

  @spec valid_hex?(String.t(), pos_integer()) :: boolean()
  defp valid_hex?(str, len) do
    String.match?(str, ~r/^[0-9a-f]{#{len}}$/)
  end
end
