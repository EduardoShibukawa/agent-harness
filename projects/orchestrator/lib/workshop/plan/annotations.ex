defmodule Workshop.Plan.Annotations do
  @moduledoc "Annotation model for plan/spec review."

  @spec new(map()) :: map()
  def new(params) when is_map(params) do
    %{
      target: Map.get(params, "target", Map.get(params, :target)),
      line: Map.get(params, "line", Map.get(params, :line)),
      comment: Map.get(params, "comment", Map.get(params, :comment)),
      severity: Map.get(params, "severity", Map.get(params, :severity, :info)),
      author: Map.get(params, "author", Map.get(params, :author)),
      trace_id: Map.get(params, "trace_id", Map.get(params, :trace_id))
    }
  end
end
