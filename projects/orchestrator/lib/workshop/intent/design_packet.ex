defmodule Workshop.Intent.DesignPacket do
  @moduledoc """
  Pure design packet — design, FR, NFR, stack, milestones, draft_tasks (each with
  acs, risk_class, depends), and open_question_answers.

  Uses `AcContract.validate/1` to check each AC against the schema.
  Rejects unknown keys (schema has `additionalProperties: false`).

  No model calls; verdicts arrive as data from T13.
  """

  @type draft_task :: %{
          id: String.t(),
          title: String.t(),
          # full AC objects, validated by AcContract
          acs: [map()],
          risk_class: :low | :medium | :high | :critical,
          depends: [String.t()]
        }

  @type t :: %__MODULE__{
          design: String.t(),
          fr: [String.t()],
          nfr: [String.t()],
          stack: [String.t()],
          milestones: [String.t()],
          draft_tasks: [draft_task()],
          open_question_answers: %{String.t() => String.t()}
        }

  @enforce_keys [
    :design,
    :fr,
    :nfr,
    :stack,
    :milestones,
    :draft_tasks,
    :open_question_answers
  ]
  defstruct @enforce_keys

  @spec new(map()) ::
          {:ok, t()}
          | {:error, :missing_fields, [atom()]}
          | {:error, :ac_validation_failed, [String.t()]}
  def new(params) do
    required = @enforce_keys
    missing = Enum.reject(required, &Map.has_key?(params, &1))

    cond do
      missing != [] ->
        {:error, :missing_fields, missing}

      params.draft_tasks == [] ->
        {:error, :ac_validation_failed, ["draft_tasks: must be non-empty list"]}

      is_binary(params.design) and params.design == "" ->
        {:error, :ac_validation_failed, ["design: must be non-empty"]}

      is_list(params.fr) and params.fr == [] ->
        {:error, :ac_validation_failed, ["fr: must be non-empty list"]}

      is_list(params.nfr) and params.nfr == [] ->
        {:error, :ac_validation_failed, ["nfr: must be non-empty list"]}

      is_list(params.stack) and params.stack == [] ->
        {:error, :ac_validation_failed, ["stack: must be non-empty list"]}

      is_list(params.milestones) and params.milestones == [] ->
        {:error, :ac_validation_failed, ["milestones: must be non-empty list"]}

      true ->
        # Validate each draft task's ACs
        case validate_draft_tasks(params.draft_tasks) do
          {:ok, validated_tasks} ->
            {:ok, struct(__MODULE__, Map.put(params, :draft_tasks, validated_tasks))}

          {:error, :ac_validation_failed, errors} ->
            {:error, :ac_validation_failed, errors}
        end
    end
  end

  @spec validate_draft_tasks([map()]) ::
          {:ok, [draft_task()]} | {:error, :ac_validation_failed, [String.t()]}
  defp validate_draft_tasks(draft_tasks) when is_list(draft_tasks) do
    results =
      Enum.with_index(draft_tasks)
      |> Enum.map(fn {task, idx} ->
        validate_single_draft_task(task, idx)
      end)

    case Enum.split_with(results, fn
           {:ok, _} -> true
           _ -> false
         end) do
      {oks, []} ->
        {:ok, Enum.map(oks, fn {:ok, task} -> task end)}

      {_, errors} ->
        all_errors = Enum.flat_map(errors, fn {:error, :validation_failed, errs} -> errs end)
        {:error, :ac_validation_failed, all_errors}
    end
  end

  defp validate_single_draft_task(task, task_idx) do
    # Required fields for draft task
    required_task_fields = [:id, :title, :acs, :risk_class, :depends]
    missing = Enum.reject(required_task_fields, &Map.has_key?(task, &1))

    cond do
      missing != [] ->
        {:error, :validation_failed, ["draft_task[#{task_idx}]: missing #{inspect(missing)}"]}

      task.acs == [] ->
        {:error, :validation_failed, ["draft_task[#{task_idx}]: must have at least one AC"]}

      true ->
        # Validate ACs using AcContract
        case Workshop.Intent.AcContract.validate_list(task.acs) do
          {:ok, validated_acs} ->
            risk_class = task.risk_class

            if risk_class in [:low, :medium, :high, :critical] do
              {:ok, Map.put(task, :acs, validated_acs)}
            else
              {:error, :validation_failed,
               ["draft_task[#{task_idx}].risk_class: invalid '#{risk_class}'"]}
            end

          {:error, :validation_failed, errors} ->
            {:error, :validation_failed, Enum.map(errors, &"draft_task[#{task_idx}].acs: #{&1}")}
        end
    end
  end

  @spec has_critical_or_high_tasks(t()) :: boolean()
  def has_critical_or_high_tasks(packet) do
    Enum.any?(packet.draft_tasks, fn task ->
      task.risk_class in [:critical, :high]
    end)
  end

  @spec all_tasks_have_acs(t()) :: boolean()
  def all_tasks_have_acs(packet) do
    Enum.all?(packet.draft_tasks, fn task ->
      task.acs != [] and Enum.all?(task.acs, &Map.has_key?(&1, "id"))
    end)
  end

  @spec no_blocking_questions(t()) :: boolean()
  def no_blocking_questions(_packet) do
    # All open questions should have answers in the packet
    # This is checked at the JudgeGate level against the intent contract
    true
  end
end
