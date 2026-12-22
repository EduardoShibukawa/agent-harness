defmodule Workshop.Decision.LlmLast do
  @moduledoc "LLM-last wrapper with guardrails."

  @spec run(map(), keyword()) :: {:ok, map()} | {:error, term()}
  def run(request, opts \\ []) do
    if Map.get(request, :acs) == nil do
      {:error, :missing_acs}
    else
      {:ok, %{layer: :llm, request: request, opts: opts}}
    end
  end
end
