defmodule Workshop.Decision.Escalation do
  @moduledoc "Escalation threshold rule."

  @spec escalate?(map()) :: boolean()
  def escalate?(verdict) when is_map(verdict) do
    Map.get(verdict, :confidence, 1.0) < 0.7 or Map.get(verdict, :error, false)
  end
end
