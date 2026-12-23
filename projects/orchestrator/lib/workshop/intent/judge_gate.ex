defmodule Workshop.Intent.JudgeGate do
  @moduledoc "Pure JUDGE gate: deterministic rubric + System-2 validation_verdict (different model family) + human approval for critical/high. Returns :pass | {:needs_changes, reasons} | {:escalate, reason}. After 2 non-pass rounds -> escalate. materialize_tasks/2 only after PASS."

  @type vv :: %{
          schema_version: String.t(),
          task_id: String.t(),
          gate: String.t(),
          validator_model: String.t(),
          verdict: String.t(),
          findings: [map()],
          scope_ok: boolean(),
          slop_budget_ok: boolean(),
          evidence_refs: [String.t()]
        }
  @type decision :: :pass | {:needs_changes, [String.t()]} | {:escalate, String.t()}

  @spec decide(DesignPacket.t(), [vv()], non_neg_integer(), boolean()) :: decision()
  def decide(p, vs, round \\ 0, human \\ false)

  def decide(p, vs, round, human) do
    reasons = det(p) ++ sys2(p, vs) ++ hum(p, human)

    cond do
      reasons == [] ->
        :pass

      round >= 2 ->
        {:escalate, "JUDGE non-pass after #{round + 1} rounds: #{Enum.join(reasons, "; ")}"}

      Enum.any?(reasons, &String.contains?(&1, "human approval")) ->
        {:escalate, Enum.join(reasons, "; ")}

      true ->
        {:needs_changes, reasons}
    end
  end

  defp det(p) do
    Enum.flat_map(
      [
        c(p.design, "design"),
        c(p.fr, "fr"),
        c(p.nfr, "nfr"),
        c(p.stack, "stack"),
        c(p.milestones, "milestones"),
        c(p.draft_tasks, "draft_tasks")
      ],
      & &1
    ) ++
      Enum.flat_map(p.draft_tasks, fn t ->
        if(t.acs == [], do: ["draft_task: must have ≥1 AC"], else: []) ++
          if t.risk_class not in [:low, :medium, :high, :critical],
            do: ["draft_task: invalid risk_class"],
            else: []
      end)
  end

  defp c(v, n) when is_binary(v),
    do: if(v != "", do: [], else: ["#{n}: must be non-empty string"])

  defp c(v, n) when is_list(v), do: if(v != [], do: [], else: ["#{n}: must be non-empty list"])
  defp c(_, n), do: ["#{n}: must be non-empty"]

  # The PASS itself must come from a known family other than the design agent's; a PASS from
  # the author's own family does not count, even beside a verdict from another family.
  defp sys2(p, vs) do
    design_fam = Workshop.Intent.DesignPacket.family(p)

    cond do
      vs == [] ->
        ["no validation_verdict (System-2 required)"]

      Enum.any?(vs, &(is_nil(&1["validator_model"]) or &1["validator_model"] == "")) ->
        ["validation_verdict missing validator_model"]

      not Enum.any?(vs, &other_family?(&1, design_fam)) ->
        [
          "System-2 verdict must come from a different model family than design agent (#{design_fam || "unknown"})"
        ]

      not Enum.any?(vs, &(&1["verdict"] == "PASS" and other_family?(&1, design_fam))) ->
        ["no PASS verdict"]

      Enum.any?(vs, fn v ->
        v["verdict"] == "PASS" and (not v["scope_ok"] or not v["slop_budget_ok"])
      end) ->
        ["PASS verdict has scope_ok=false or slop_budget_ok=false"]

      true ->
        []
    end
  end

  defp other_family?(verdict, design_fam) do
    fam = Workshop.Intent.DesignPacket.family_of(verdict["validator_model"])
    not is_nil(fam) and not is_nil(design_fam) and fam != design_fam
  end

  defp hum(p, a) do
    if Workshop.Intent.DesignPacket.has_critical_or_high_tasks(p) and not a,
      do: ["human approval required for critical/high tasks"],
      else: []
  end

  @spec materialize_tasks(DesignPacket.t(), decision()) ::
          {:ok, [map()]} | {:error, :judge_not_passed, String.t()}
  def materialize_tasks(p, :pass) do
    {:ok,
     Enum.map(p.draft_tasks, fn t ->
       %{
         id: t.id,
         title: t.title,
         acs: t.acs,
         risk_class: t.risk_class,
         depends: t.depends,
         status: :ready,
         attempt: 0
       }
     end)}
  end

  def materialize_tasks(_, d), do: {:error, :judge_not_passed, "JUDGE not passed: #{inspect(d)}"}
end
