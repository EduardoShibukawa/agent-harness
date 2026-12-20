defmodule Workshop.Merge.Failure do
  @moduledoc "Post-merge failure policy, root cause and learning proposal (SPEC-H64 AC-5)."

  @protected ["crates/hkit-core/", "schemas/", "harness.yaml", ".github/workflows/", "mise.toml"]

  @spec policy(atom(), keyword() | map()) :: :revert_first | :fix_forward
  def policy(severity, opts \\ []) do
    if severity == :low and get(opts, :fix_forward_approved, false) == true do
      :fix_forward
    else
      :revert_first
    end
  end

  @spec root_cause(atom()) :: String.t()
  def root_cause(:test_failure), do: "regression"
  def root_cause(:flake), do: "flaky_test"
  def root_cause(:config), do: "config_drift"
  def root_cause(:dependency), do: "dependency_break"
  def root_cause(:secret_leak), do: "secret_leak"
  def root_cause(_), do: "unknown"

  @spec proposal(map()) :: {:ok, map()} | {:error, term()}
  def proposal(params) when is_map(params) do
    evidence = Map.get(params, :evidence, [])
    regression = Map.get(params, :regression_test)
    paths = Map.get(params, :paths, [])

    cond do
      not is_list(evidence) or evidence == [] or is_nil(Map.get(params, :mechanism)) ->
        {:error, :missing_evidence}

      regression in [nil, ""] ->
        {:error, :missing_regression_test}

      Enum.any?(paths, &protected?/1) ->
        {:error, :protected_path}

      true ->
        {:ok,
         %{
           mechanism: Map.get(params, :mechanism),
           root_cause: Map.get(params, :root_cause, "unknown"),
           evidence: evidence,
           regression_test: regression,
           eval_case: Map.get(params, :eval_case),
           provenance: Map.get(params, :provenance, %{}),
           threshold_change: false,
           status: "proposed"
         }}
    end
  end

  @doc "Compact entry injected into the next session context."
  @spec context_entry(map()) :: map()
  def context_entry(proposal) do
    %{
      mechanism: proposal.mechanism,
      root_cause: proposal.root_cause,
      learning: proposal.regression_test,
      provenance: proposal.provenance
    }
  end

  defp protected?(path), do: Enum.any?(@protected, &String.contains?(to_string(path), &1))
  defp get(opts, key, default) when is_map(opts), do: Map.get(opts, key, default)
  defp get(opts, key, default), do: Keyword.get(opts, key, default)
end
