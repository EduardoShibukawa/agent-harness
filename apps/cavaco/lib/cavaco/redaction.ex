defmodule Cavaco.Redaction do
  @moduledoc "Redact secret/PII patterns before persistence."

  @patterns [
    ~r/sk-[A-Za-z0-9_-]+/,
    ~r/ghp_[A-Za-z0-9]+/,
    ~r/nvapi-[A-Za-z0-9_-]+/,
    ~r/Bearer\s+[A-Za-z0-9._-]+/i
  ]

  @spec redact(term()) :: term()
  def redact(value) when is_binary(value) do
    Enum.reduce(@patterns, value, fn pat, acc -> Regex.replace(pat, acc, "[REDACTED]") end)
  end

  def redact(value) when is_map(value) do
    Map.new(value, fn {k, v} -> {k, redact(v)} end)
  end

  def redact(value) when is_list(value) do
    Enum.map(value, &redact/1)
  end

  def redact(value), do: value

  @spec canary?() :: boolean()
  def canary? do
    redact("token sk-secret123") == "token [REDACTED]"
  end
end
