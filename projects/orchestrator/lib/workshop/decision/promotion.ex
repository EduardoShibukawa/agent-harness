defmodule Workshop.Decision.Promotion do
  @moduledoc "Baseline-gated promotion."

  @spec evaluate(map(), map(), non_neg_integer()) ::
          {:ok, :promote | :keep} | {:error, :insufficient_data | :regression}
  def evaluate(_candidate, _active, sample) when sample < 5 do
    {:error, :insufficient_data}
  end

  def evaluate(candidate, active, _sample) do
    if Map.get(candidate, :score, 0) < Map.get(active, :score, 0) do
      {:error, :regression}
    else
      {:ok, :promote}
    end
  end
end
