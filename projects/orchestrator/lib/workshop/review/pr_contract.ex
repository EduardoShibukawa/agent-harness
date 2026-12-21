defmodule Workshop.Review.PrContract do
  @moduledoc """
  Pure PR review contract (SPEC-H62 §5, AC-4): links intent/spec/task and every acceptance
  criterion to evidence bound to a commit hash, carries the risk class and the review tier
  it requires, what/why/risk/rollback and exactly one review question. It renders a local
  document only; nothing here pushes or merges (SPEC-H65: MVP never auto-merges).
  """

  @type risk_class :: :low | :medium | :high | :critical
  @type ac_evidence :: %{ac_id: String.t(), recipe: String.t(), evidence_hash: String.t()}
  @type t :: %__MODULE__{}

  @fields [:task_id, :intent_id, :spec_id, :acs, :risk_class, :what, :why] ++
            [:risk, :rollback, :question, :commit_sha, :trace_id, :implementer, :reviewer]
  defstruct [:review_tier | @fields]

  @doc "Builds a contract; fails closed on any empty field or any AC without an evidence hash."
  @spec new(map()) ::
          {:ok, t()} | {:error, {:missing_fields, [atom()]}} | {:error, :same_actor}
  def new(params) do
    missing = Enum.filter(@fields, &(Map.get(params, &1) in [nil, "", []]))

    acs_without_evidence =
      Enum.filter(Map.get(params, :acs, []), &(&1.evidence_hash in [nil, ""]))

    cond do
      missing != [] ->
        {:error, {:missing_fields, missing}}

      acs_without_evidence != [] ->
        {:error, {:missing_fields, [:evidence_hash]}}

      params.implementer == params.reviewer ->
        {:error, :same_actor}

      true ->
        {:ok, struct(__MODULE__, Map.put(params, :review_tier, review_tier(params.risk_class)))}
    end
  end

  @doc "SPEC-H65 human gate: high/critical need L1 owner approval, everything else L2 review."
  @spec review_tier(risk_class()) :: String.t()
  def review_tier(risk_class) when risk_class in [:high, :critical], do: "L1"
  def review_tier(_risk_class), do: "L2"

  @doc "Renders the PR body markdown."
  @spec body(t()) :: String.t()
  def body(contract) do
    ac_lines =
      Enum.map(contract.acs, fn ac ->
        "- #{contract.spec_id}:#{ac.ac_id} evidence #{ac.evidence_hash} (recipe: `#{ac.recipe}`)"
      end)

    Enum.join(
      [
        "# PR: #{contract.task_id}",
        "",
        "Intent: #{contract.intent_id} | Spec: #{contract.spec_id} | Commit: #{contract.commit_sha}",
        "Risk class: #{contract.risk_class} | Review tier: #{contract.review_tier} | Trace: #{contract.trace_id}",
        "Implementer: #{contract.implementer} | Reviewer: #{contract.reviewer} (independent review)",
        "Auto-merge: disabled (human merge via `mix workshop.answer --merged <sha>`)",
        "",
        "What: #{contract.what}",
        "Why: #{contract.why}",
        "Risk: #{contract.risk}",
        "Rollback: #{contract.rollback}",
        "",
        "## Acceptance criteria and evidence" | ac_lines
      ] ++ ["", "## Review question", "", contract.question, ""],
      "\n"
    )
  end
end
