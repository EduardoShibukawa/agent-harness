defmodule Workshop.Decision.Classifier do
  @moduledoc "Free/local classifier: keyword-based, returns decision or :fall_through."

  @spec classify(map()) :: {:decide, term(), String.t()} | :fall_through
  def classify(request) when is_map(request) do
    text =
      request
      |> Map.get(:text, Map.get(request, "text", ""))
      |> to_string()
      |> String.downcase()

    cond do
      text == "" -> :fall_through
      String.contains?(text, ["approve", "yes", "ok"]) -> {:decide, :approve, "keyword:approve"}
      String.contains?(text, ["deny", "no", "reject"]) -> {:decide, :deny, "keyword:deny"}
      true -> :fall_through
    end
  end
end

EOF
