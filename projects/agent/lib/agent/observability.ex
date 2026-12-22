defmodule Agent.Observability do
  @moduledoc "Emit events/spans with trace IDs; optional local OTLP JSON export."

  @spec emit(map()) :: :ok
  def emit(event) when is_map(event) do
    redacted = Agent.Redaction.redact(event)
    _ = redacted
    :ok
  end

  @spec span(map()) :: map()
  def span(attrs) when is_map(attrs) do
    Agent.Trace.span(attrs)
  end

  @spec export(String.t(), map()) :: :ok | {:error, term()}
  def export(path, data) when is_binary(path) do
    File.mkdir_p!(Path.dirname(path))
    File.write(path, JSON.encode!(Agent.Redaction.redact(data)))
  end
end
