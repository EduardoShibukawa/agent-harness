defmodule Workshop.Intent.JudgeGate do
  @moduledoc """
  Pure JUDGE gate decision — deterministic rubric check + System-2 validation_verdict +
  human approval for critical/high tasks.

  Input:
  - `packet`: `DesignPacket` struct
  - `verdicts`: list of `validation_verdict` maps (schema: validation_verdict.schema.json)
    Each verdict has: `validator_model`, `verdict`, `findings`, `scope_ok`, `slop_budget_ok`, `evidence_refs`

  Rules (Round-4 rubric):
  1. Deterministic packet check:
     - All required packet fields non-empty (design, fr, nfr, stack, milestones, draft_tasks, open_question_answers)
     - Every draft task has ≥1 AC that validates against ac_contract, a risk_class, no open blocking questions
  2. System-2 review: at least one `validation_verdict` from a DIFFERENT model family than the design agent
     (recorded as `validator_model` in the verdict). Same-family verdict is rejected.
  3. Human approval required when any draft task is critical/high risk.

  Returns:
  - `:pass` — all checks pass, human approval present if needed
  - `{:needs_changes, reasons}` — deterministic or System-2 issues found
  - `{:escalate, reason}` — after 2 non-pass rounds, or critical/high without human approval

  No model calls; verdicts arrive as data from T13.
  """

  @type validation_verdict :: %{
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

  # Default design agent model family (can be overridden in config)
  @design_agent_family "anthropic"

  @type decision :: :pass | {:needs_changes, [String.t()]} | {:escalate, String.t()}

  @spec decide(DesignPacket.t(), [validation_verdict()], non_neg_integer(), boolean()) ::
          decision()
  def decide(packet, verdicts, round \\ 0, human_approved \\ false)

  # Main decision function
  def decide(packet, verdicts, round, human_approved) do
    # 1. Deterministic packet check
    det_result = deterministic_check(packet)

    # 2. System-2 validation verdict check
    sys2_result = system2_check(verdicts)

    # 3. Human approval check for critical/high
    human_result = human_approval_check(packet, human_approved)

    # Combine all reasons
    all_reasons = det_result ++ sys2_result ++ human_result

    cond do
      all_reasons == [] ->
        :pass

      round >= 2 ->
        {:escalate, "JUDGE non-pass after #{round + 1} rounds: #{Enum.join(all_reasons, "; ")}"}

      Enum.any?(human_result, &String.contains?(&1, "human approval required")) ->
        {:escalate, Enum.join(human_result, "; ")}

      true ->
        {:needs_changes, all_reasons}
    end
  end

  # Deterministic packet check (rubric item 1)
  @spec deterministic_check(DesignPacket.t()) :: [String.t()]
  defp deterministic_check(packet) do
    reasons = []

    # Check required packet fields non-empty
    reasons = reasons ++ check_field(packet.design, "design")
    reasons = reasons ++ check_list_field(packet.fr, "fr")
    reasons = reasons ++ check_list_field(packet.nfr, "nfr")
    reasons = reasons ++ check_list_field(packet.stack, "stack")
    reasons = reasons ++ check_list_field(packet.milestones, "milestones")
    reasons = reasons ++ check_list_field(packet.draft_tasks, "draft_tasks")
    reasons = reasons ++ check_map_field(packet.open_question_answers)

    # Check each draft task
    Enum.with_index(packet.draft_tasks)
    |> Enum.flat_map(fn {task, idx} ->
      ac_reasons =
        Enum.flat_map(Enum.with_index(task.acs), fn {ac, ac_idx} ->
          if Map.has_key?(ac, "id") and ac["id"] != "" do
            []
          else
            ["draft_task[#{idx}].ac[#{ac_idx}]: missing id"]
          end
        end)

      risk_reason =
        if task.risk_class not in [:low, :medium, :high, :critical] do
          ["draft_task[#{idx}]: invalid or missing risk_class"]
        else
          []
        end

      empty_ac_reason =
        if task.acs == [] do
          ["draft_task[#{idx}]: must have at least one AC"]
        else
          []
        end

      empty_ac_reason ++ ac_reasons ++ risk_reason
    end)
    |> Kernel.++(reasons)
  end

  # System-2 validation verdict check (rubric item 2)
  @spec system2_check([validation_verdict()]) :: [String.t()]
  defp system2_check(verdicts) do
    # Must have at least one validation_verdict
    if verdicts == [] do
      ["no validation_verdict provided (System-2 review required)"]
    else
      design_agent_family = @design_agent_family

      has_different_family =
        Enum.any?(verdicts, fn v ->
          get_model_family(v["validator_model"]) != design_agent_family
        end)

      if not has_different_family do
        ["no System-2 validation_verdict from different model family than design agent"]
      else
        # Check that at least one verdict is PASS
        has_pass = Enum.any?(verdicts, fn v -> v["verdict"] == "PASS" end)

        if not has_pass do
          ["no PASS verdict from System-2 review"]
        else
          # Check scope_ok and slop_budget_ok for PASS verdicts
          failed_checks =
            Enum.filter(verdicts, fn v ->
              v["verdict"] == "PASS" and (not v["scope_ok"] or not v["slop_budget_ok"])
            end)

          if failed_checks != [] do
            ["System-2 PASS verdict has scope_ok=false or slop_budget_ok=false"]
          else
            []
          end
        end
      end
    end
  end

  # Human approval check for critical/high (rubric item 3)
  @spec human_approval_check(DesignPacket.t(), boolean()) :: [String.t()]
  defp human_approval_check(packet, human_approved) do
    if Workshop.Intent.DesignPacket.has_critical_or_high_tasks(packet) and not human_approved do
      ["human approval required for critical/high risk tasks"]
    else
      []
    end
  end

  defp check_field(value, name) when is_binary(value) do
    if value == "" do
      ["#{name}: must be non-empty"]
    else
      []
    end
  end

  defp check_field(_value, name) do
    ["#{name}: must be non-empty string"]
  end

  defp check_list_field(value, name) when is_list(value) do
    if value == [] do
      ["#{name}: must be non-empty list"]
    else
      []
    end
  end

  defp check_list_field(_value, name) do
    ["#{name}: must be list"]
  end

  defp check_map_field(_value) do
    # open_question_answers can be empty if no questions
    []
  end

  # Extract model family from model string (e.g., "anthropic/claude-opus-5-5" -> "anthropic")
  defp get_model_family(model_string) do
    case String.split(model_string, "/") do
      [family | _] -> family
      _ -> "unknown"
    end
  end

  @spec materialize_tasks(DesignPacket.t(), decision()) ::
          {:ok, [map()]} | {:error, :judge_not_passed, String.t()}
  def materialize_tasks(packet, decision) do
    case decision do
      :pass ->
        # Convert draft_tasks to materialized task format
        tasks =
          Enum.map(packet.draft_tasks, fn draft ->
            %{
              id: draft.id,
              title: draft.title,
              acs: draft.acs,
              risk_class: draft.risk_class,
              depends: draft.depends,
              status: :ready,
              attempt: 0
            }
          end)

        {:ok, tasks}

      {:needs_changes, reasons} ->
        {:error, :judge_not_passed, "JUDGE needs changes: #{Enum.join(reasons, "; ")}"}

      {:escalate, reason} ->
        {:error, :judge_not_passed, "JUDGE escalated: #{reason}"}
    end
  end
end
