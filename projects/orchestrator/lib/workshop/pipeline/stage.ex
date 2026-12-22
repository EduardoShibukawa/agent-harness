defmodule Workshop.Pipeline.Stage do
  @moduledoc "Stage contract: run/2 returns {:ok, result}, {:error, reason} or {:escalate, packet}."

  @callback run(map(), map()) :: {:ok, map()} | {:error, term()} | {:escalate, map()}

  @spec run(module(), map(), map()) :: {:ok, map()} | {:error, term()} | {:escalate, map()}
  def run(stage, input, ctx) when is_atom(stage) do
    stage.run(input, ctx)
  end
end
