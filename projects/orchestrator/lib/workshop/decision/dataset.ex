defmodule Workshop.Decision.Dataset do
  @moduledoc "Redacted labeled dataset builder."

  @spec build([map()]) :: [map()]
  def build(records) when is_list(records) do
    Enum.map(records, fn r ->
      %{label: Map.get(r, :label), features: Map.get(r, :features, %{})}
    end)
  end
end
