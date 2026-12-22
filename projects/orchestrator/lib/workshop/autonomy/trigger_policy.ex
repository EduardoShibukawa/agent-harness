defmodule Workshop.Autonomy.TriggerPolicy do
  @moduledoc "Pure trigger policy for owner wake."

  @spec decide(map()) :: :automatic | :owner
  def decide(signals) when is_map(signals) do
    cond do
      Map.get(signals, :risk, 0) > 0.8 -> :owner
      Map.get(signals, :confidence, 1.0) < 0.5 -> :owner
      Map.get(signals, :failed_verify, false) -> :owner
      true -> :automatic
    end
  end
end
