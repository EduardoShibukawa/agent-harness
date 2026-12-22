defmodule Workshop.Intake.Trigger do
  @moduledoc "Normalize inbound requests from any source into an INTENT draft."

  @sources ~w(chat slack github_issue schedule monitoring feedback)a

  @spec normalize(term(), map()) :: {:ok, map()} | {:error, term()}
  def normalize(source, params) when is_map(params) do
    src = to_source(source)

    if src in @sources do
      {:ok,
       %{
         source: src,
         requester: Map.get(params, "requester", Map.get(params, :requester)),
         trace_id: Map.get(params, "trace_id", Map.get(params, :trace_id)),
         request: Map.get(params, "request", Map.get(params, :request)),
         status: :draft
       }}
    else
      {:error, :unknown_source}
    end
  end

  def normalize(_source, _params), do: {:error, :malformed}

  defp to_source(s) when is_atom(s), do: s

  defp to_source(s) when is_binary(s) do
    try do
      String.to_existing_atom(s)
    rescue
      _ -> nil
    end
  end

  defp to_source(_), do: nil
end
