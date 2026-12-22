defmodule Workshop.Pipeline.Registry do
  @moduledoc "Registry of pipeline stages."

  @spec new() :: map()
  def new, do: %{}

  @spec register(map(), atom(), module()) :: map()
  def register(registry, name, stage)
      when is_map(registry) and is_atom(name) and is_atom(stage) do
    Map.put(registry, name, stage)
  end

  @spec get(map(), atom()) :: {:ok, module()} | {:error, :missing_stage}
  def get(registry, name) when is_map(registry) do
    case Map.get(registry, name) do
      nil -> {:error, :missing_stage}
      stage -> {:ok, stage}
    end
  end

  @spec run_stage(map(), atom(), map(), map()) ::
          {:ok, map()} | {:error, term()} | {:escalate, map()}
  def run_stage(registry, name, input, ctx) do
    case get(registry, name) do
      {:error, _} = err -> err
      {:ok, stage} -> Workshop.Pipeline.Stage.run(stage, input, ctx)
    end
  end
end
