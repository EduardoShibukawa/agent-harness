defmodule Workshop.Observability.Metrics do
  @moduledoc "Versioned metrics with recompute path."

  @spec recompute(map()) :: map()
  def recompute(data) when is_map(data), do: data
end
