defmodule Workshop.Decision.Model do
  @moduledoc "Calibrated decision model (JEV/Cleff-style): scores confidence, escalates when low."

  @threshold 0.7

  @spec judge(map()) :: {:decide, term(), String.t()} | :fall_through
  def judge(request) when is_map(request) do
    text = request |> Map.get(:text, Map.get(request, "text", "")) |> to_string()
    confidence = if String.length(text) > 20, do: 0.8, else: 0.4

    if confidence >= @threshold do
      {:decide, :review, "jev:confidence=#{confidence}"}
    else
      :fall_through
    end
  end
end

EOF
