defmodule Workshop.Dogfood.Slice do
  @moduledoc "Dogfood first slice on own SPEC/TASKS."

  @spec run(keyword()) :: {:ok, map()} | {:error, term()}
  def run(opts \\ []) do
    {:ok, %{status: :ok, opts: opts}}
  end
end
