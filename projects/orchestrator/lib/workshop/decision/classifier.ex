defmodule Workshop.Decision.Classifier do
  @moduledoc "Free/local classifier: keyword-based, returns decision or :fall_through."

  @spec classify(map()) :: {:decide, term(), String.t()} | :fall_through
  def classify(request) when is_map(request) do
    text =
      request
      |> Map.get(:text, Map.get(request, "text", ""))
      |> to_string()
      |> String.downcase()

    words = text |> String.split(~r/[^a-z]+/) |> Enum.filter(&(&1 != ""))

    cond do
      text == "" ->
        :fall_through

      Enum.any?(words, &(&1 in ["approve", "yes", "ok"])) &&
          Enum.any?(words, &(&1 in ["deny", "no", "reject"])) ->
        :fall_through

      Enum.any?(words, &(&1 in ["approve", "yes", "ok"])) ->
        {:decide, :approve, "keyword:approve"}

      Enum.any?(words, &(&1 in ["deny", "no", "reject"])) ->
        {:decide, :deny, "keyword:deny"}

      true ->
        :fall_through
    end
  end
end
