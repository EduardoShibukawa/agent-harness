defmodule Cavaco.Observability do
  @moduledoc "Emit events/spans with trace IDs; optional local OTLP JSON export."

  @spec emit(map()) :: :ok
  def emit(event) when is_map(event) do
    redacted = Cavaco.Redaction.redact(event)
    _ = redacted
    :ok
  end

  @spec span(map()) :: map()
  def span(attrs) when is_map(attrs) do
    Cavaco.Trace.span(attrs)
  end

  @spec export(String.t(), map()) :: :ok | {:error, term()}
  def export(path, data) when is_binary(path) do
    File.mkdir_p!(Path.dirname(path))
    File.write(path, JSON.encode!(Cavaco.Redaction.redact(data)))
  end
end
