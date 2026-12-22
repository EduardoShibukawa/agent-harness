defmodule Workshop.Decision.Policy do
  @moduledoc "Deterministic policy rules."

  @spec evaluate(map(), [map()]) :: {:decide, term(), String.t()} | :fall_through
  def evaluate(request, rules) when is_map(request) and is_list(rules) do
    case Enum.find(rules, fn r -> rule_matches?(r, request) end) do
      nil -> :fall_through
      r -> {:decide, Map.get(r, :decision), Map.get(r, :reason, "rule")}
    end
  end

  defp rule_matches?(rule, request) do
    cond do
      Map.has_key?(rule, :when) -> rule.when.(request)
      true -> true
    end
  end
end
