defmodule Workshop.Plan.Review do
  @moduledoc "Plan/spec review with approve/deny and revision diff."

  @spec decide(map(), atom(), String.t()) :: {:ok, map()} | {:error, term()}
  def decide(review, decision, feedback) when decision in [:approve, :deny] do
    {:ok, Map.merge(review, %{decision: decision, feedback: feedback, status: :decided})}
  end

  def decide(_review, _decision, _feedback), do: {:error, :invalid_decision}

  @spec diff(map(), map()) :: map()
  def diff(a, b) when is_map(a) and is_map(b) do
    keys_a = Map.keys(a) |> MapSet.new()
    keys_b = Map.keys(b) |> MapSet.new()
    added = MapSet.difference(keys_b, keys_a) |> MapSet.to_list()
    removed = MapSet.difference(keys_a, keys_b) |> MapSet.to_list()

    changed =
      MapSet.intersection(keys_a, keys_b)
      |> Enum.filter(fn k -> Map.get(a, k) != Map.get(b, k) end)

    %{added: added, removed: removed, changed: changed}
  end
end
