defmodule Cavaco.Tools do
  @moduledoc "Tool registry (minimal)."

  @type runner :: (map(), map() -> {:ok, term()} | {:error, term()})

  @spec register(String.t(), map(), runner()) :: :ok
  def register(name, schema, runner) do
    _ = {name, schema, runner}
    :ok
  rescue
    _ -> :error
  end

  def __init__(initial_tools) when is_list(initial_tools) do
    :ok
  end

  @spec list(map()) :: [map()]
  def list(_ctx \\ %{}) do
    []
  end

  @spec execute(String.t(), map(), map()) :: {:error, term()}
  def execute(name, _args, _ctx \\ %{}) do
    {:error, "unknown tool: #{name}"}
  end
end
