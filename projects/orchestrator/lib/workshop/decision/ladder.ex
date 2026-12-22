defmodule Workshop.Decision.Ladder do
  @moduledoc "Ordered layer chain: deterministic -> classifier -> JEV -> LLM. Cheapest sufficient layer wins; failures fall through."

  @spec run(map(), [function() | {atom(), function()}], keyword()) ::
          {:ok, map()} | {:error, term()}
  def run(request, layers, opts \\ []) when is_map(request) and is_list(layers) do
    audit = Keyword.get(opts, :audit, fn _ -> :ok end)
    trace_id = Map.get(request, :trace_id) || Map.get(request, "trace_id")

    Enum.reduce_while(layers, {:error, :no_decision}, fn entry, _acc ->
      {name, layer} = normalize(entry)

      case layer.(request) do
        {:decide, decision, reason} ->
          audit.(%{layer: name, decision: decision, reason: reason, trace_id: trace_id})
          {:halt, {:ok, %{decision: decision, reason: reason, layer: name, trace_id: trace_id}}}

        :fall_through ->
          {:cont, {:error, :fall_through}}

        {:error, _} = e ->
          audit.(%{layer: name, error: e, trace_id: trace_id})
          {:cont, e}
      end
    end)
  end

  defp normalize({name, fun}) when is_atom(name) and is_function(fun, 1), do: {name, fun}
  defp normalize(fun) when is_function(fun, 1), do: {:layer, fun}
end
