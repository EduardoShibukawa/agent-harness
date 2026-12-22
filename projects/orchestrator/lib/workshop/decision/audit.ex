defmodule Workshop.Decision.Audit do
  @moduledoc "Emit decision audit records."

  @spec record(map()) :: map()
  def record(data) when is_map(data), do: data
end
