defmodule Workshop.Autonomy.Runner do
  @moduledoc "Autonomous runner pulling approved INTENTs."

  @spec run([map()], map(), [function()]) :: {:ok, map()} | {:error, term()}
  def run(queue, ctx, stages \\ []) when is_list(queue) and is_map(ctx) do
    results =
      Enum.map(queue, fn intent ->
        stage_results =
          Enum.reduce(stages, {:ok, intent}, fn stage, {:ok, acc} ->
            case stage.(acc, ctx) do
              {:ok, r} -> {:ok, r}
              other -> other
            end
          end)

        {intent, stage_results}
      end)

    {:ok, %{processed: length(queue), results: results, ctx: ctx}}
  end
end
