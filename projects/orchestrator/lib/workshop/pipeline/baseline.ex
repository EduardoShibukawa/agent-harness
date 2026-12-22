defmodule Workshop.Pipeline.Baseline do
  @moduledoc "Baseline gate: seed first run, fail on drop."

  @spec seed?(map()) :: boolean()
  def seed?(baseline) when is_map(baseline), do: not Map.has_key?(baseline, :reference)

  @spec check(map(), map()) :: :ok | {:error, :baseline_drop}
  def check(current, reference) when is_map(current) and is_map(reference) do
    if Map.get(current, :score, 0) < Map.get(reference, :score, 0) do
      {:error, :baseline_drop}
    else
      :ok
    end
  end
end
