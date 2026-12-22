defmodule Workshop.Pipeline.Judge do
  @moduledoc "Cheap first pass + escalation to System-2 on uncertainty."

  @spec judge(map(), keyword()) :: %{
          verdict: atom(),
          confidence: float(),
          escalated: boolean(),
          reason: String.t()
        }
  def judge(_input, opts \\ []) do
    confidence = Keyword.get(opts, :confidence, 0.9)
    escalated = confidence < 0.7

    %{
      verdict: :pass,
      confidence: confidence,
      escalated: escalated,
      reason: if(escalated, do: "low confidence", else: "ok"),
      model: Keyword.get(opts, :model, "cheap")
    }
  end
end
