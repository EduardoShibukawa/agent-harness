defmodule Workshop.Verify.DodGate do
  @moduledoc """
  Fail-closed Definition of Done checklist (SPEC-H66 §5).

  `check/1` is pure over one evidence map: `{:ok, %{verdict: "PASS"}}` only when every item
  passes, else `{:error, reasons}` with one atom per failed item (`:ac_missing`, `:ac_failed`,
  `:receipt_missing`, `:receipt_invalid`, `:receipt_stale`, `:tests_skipped`, `:docs_missing`,
  `:trace_missing`, `:review_missing`, `:approval_missing`, `:open_escalation`). Missing or
  malformed keys fail closed and never raise.
  """

  @high_risk [:high, :critical]

  @spec check(map()) :: {:ok, %{verdict: String.t()}} | {:error, [atom()]}
  def check(evidence) when is_map(evidence) do
    case failures(evidence) do
      [] -> {:ok, %{verdict: "PASS"}}
      reasons -> {:error, reasons}
    end
  end

  def check(_not_a_map), do: check(%{})

  defp failures(e) do
    [
      ac_reason(e),
      receipt_reasons(e),
      tests_skipped_reason(e),
      docs_reason(e),
      trace_reason(e),
      review_reason(e),
      approval_reason(e),
      escalation_reason(e)
    ]
    |> List.flatten()
    |> Enum.reject(&is_nil/1)
  end

  defp ac_reason(e) do
    case Map.get(e, :ac_results) do
      [_ | _] = results -> if Enum.all?(results, &ac_pass?/1), do: nil, else: :ac_failed
      _ -> :ac_missing
    end
  end

  defp ac_pass?(r) when is_map(r) do
    Map.get(r, :verdict) == :pass and Map.get(r, :exit_code) == 0 and
      positive_integer?(Map.get(r, :tests_run)) and present?(Map.get(r, :output_digest))
  end

  defp ac_pass?(_not_a_map), do: false

  defp receipt_reasons(e) do
    case Map.get(e, :receipt) do
      r when is_map(r) ->
        [
          if(valid_receipt?(r), do: nil, else: :receipt_invalid),
          if(receipt_bound?(r, e), do: nil, else: :receipt_stale)
        ]

      _ ->
        [:receipt_missing]
    end
  end

  defp valid_receipt?(r) do
    Map.get(r, :verdict) == "PASS" and present?(Map.get(r, :receipt_hash)) and
      positive_integer?(Map.get(r, :tests_run))
  end

  defp receipt_bound?(r, e) do
    Map.get(r, :working_tree_hash) == Map.get(e, :tree_hash) and
      present?(Map.get(r, :working_tree_hash))
  end

  defp tests_skipped_reason(e) do
    if Map.get(e, :tests_skipped) == true, do: :tests_skipped, else: nil
  end

  defp docs_reason(e) do
    unless Map.get(e, :docs_updated) == true or present?(Map.get(e, :docs_reason)),
      do: :docs_missing
  end

  defp trace_reason(e) do
    unless present?(Map.get(e, :trace_id)) and present?(Map.get(e, :span_id)), do: :trace_missing
  end

  defp review_reason(e) do
    implementer = Map.get(e, :implementer)
    reviewer = Map.get(e, :reviewer)
    independent = present?(implementer) and present?(reviewer) and implementer != reviewer
    unless independent and Map.get(e, :review_verdict) == :pass, do: :review_missing
  end

  defp approval_reason(e) do
    if Map.get(e, :risk_class) in @high_risk and Map.get(e, :human_approval) != true,
      do: :approval_missing
  end

  defp escalation_reason(e) do
    case Map.get(e, :open_escalations) do
      [_ | _] -> :open_escalation
      _ -> nil
    end
  end

  defp positive_integer?(v), do: is_integer(v) and v > 0
  defp present?(v), do: is_binary(v) and String.trim(v) != ""
end
