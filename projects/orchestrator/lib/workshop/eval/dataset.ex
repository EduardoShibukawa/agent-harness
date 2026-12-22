defmodule Workshop.Eval.Dataset do
  @moduledoc "Turn failed real runs into redacted dataset cases."

  @spec build(map(), [map()]) :: map()
  def build(record, spans \\ []) when is_map(record) do
    Workshop.Eval.Recorder.dataset_case(record, spans)
  end

  @spec sufficient?(non_neg_integer(), non_neg_integer()) :: boolean()
  def sufficient?(sample, threshold \\ 5) when is_integer(sample) and is_integer(threshold) do
    sample >= threshold
  end

  @spec decision([map()]) :: {:ok, :keep | :drop} | {:error, :insufficient_data}
  def decision(records) when is_list(records) do
    if length(records) < 5 do
      {:error, :insufficient_data}
    else
      {:ok, :keep}
    end
  end
end
