defmodule Workshop.Intent.DesignPacket do
  @moduledoc "Pure design packet: design, fr, nfr, stack, milestones, draft_tasks (acs, risk_class, depends), open_question_answers, design_agent_model. ACs validated via AcContract."

  @type dt :: %{
          id: String.t(),
          title: String.t(),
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
          draft_tasks: [dt()],
          open_question_answers: map(),
          design_agent_model: String.t()
        }

  @enforce_keys [
    :design,
    :fr,
    :nfr,
    :stack,
    :milestones,
    :draft_tasks,
    :open_question_answers,
    :design_agent_model
  ]
  @derive {JSON.Encoder,
           only: [
             :design,
             :fr,
             :nfr,
             :stack,
             :milestones,
             :draft_tasks,
             :open_question_answers,
             :design_agent_model
           ]}
  defstruct @enforce_keys

  @spec new(map()) ::
          {:ok, t()}
          | {:error, :missing_fields, [atom()]}
          | {:error, :ac_validation_failed, [String.t()]}
  def new(p) do
    missing = Enum.reject(@enforce_keys, &Map.has_key?(p, &1))

    cond do
      missing != [] ->
        {:error, :missing_fields, missing}

      p.draft_tasks == [] ->
        {:error, :ac_validation_failed, ["draft_tasks: must be non-empty list"]}

      p.design == "" ->
        {:error, :ac_validation_failed, ["design: must be non-empty"]}

      p.fr == [] ->
        {:error, :ac_validation_failed, ["fr: must be non-empty list"]}

      p.nfr == [] ->
        {:error, :ac_validation_failed, ["nfr: must be non-empty list"]}

      p.stack == [] ->
        {:error, :ac_validation_failed, ["stack: must be non-empty list"]}

      p.milestones == [] ->
        {:error, :ac_validation_failed, ["milestones: must be non-empty list"]}

      p.design_agent_model == "" ->
        {:error, :ac_validation_failed, ["design_agent_model: must be non-empty"]}

      true ->
        validate_tasks(p.draft_tasks, p)
    end
  end

  defp validate_tasks(tasks, params) do
    case Enum.with_index(tasks)
         |> Enum.map(&validate_task/1)
         |> Enum.split_with(&match?({:ok, _}, &1)) do
      {oks, []} ->
        {:ok,
         struct(__MODULE__, Map.put(params, :draft_tasks, Enum.map(oks, fn {:ok, t} -> t end)))}

      {_, errs} ->
        {:error, :ac_validation_failed,
         List.flatten(Enum.map(errs, fn {:error, :validation_failed, e} -> e end))}
    end
  end

  defp validate_task({%{acs: acs} = task, idx}) when is_list(acs) and acs != [] do
    case Workshop.Intent.AcContract.validate_list(acs) do
      {:ok, a} ->
        {:ok, Map.put(task, :acs, a)}

      {:error, :validation_failed, e} ->
        {:error, :validation_failed, Enum.map(e, &"draft_task[#{idx}].acs: #{&1}")}
    end
  end

  defp validate_task({%{id: _id}, idx}),
    do: {:error, :validation_failed, ["draft_task[#{idx}]: must have at least one AC"]}

  @spec new!(map()) :: t()
  def new!(p) do
    res = new(p)
    if elem(res, 0) == :ok, do: elem(res, 1), else: raise(inspect(elem(res, 1)))
  end

  @spec has_critical_or_high_tasks(t()) :: boolean()
  def has_critical_or_high_tasks(p),
    do: Enum.any?(p.draft_tasks, &(&1.risk_class in [:critical, :high]))

  @spec all_tasks_have_acs(t()) :: boolean()
  def all_tasks_have_acs(p),
    do:
      Enum.all?(p.draft_tasks, fn t ->
        t.acs != [] and Enum.all?(t.acs, &Map.has_key?(&1, "id"))
      end)

  @doc """
  The model family of the packet's `design_agent_model`; `nil` when unknown.
  """
  @spec family(t()) :: String.t() | nil
  def family(p), do: family_of(p.design_agent_model)

  @doc """
  The family of a model name: the path segment before the last one, so a router prefix does not
  count (`openrouter/nvidia/x` and `nvidia/nvidia/x` are both `nvidia`). A name without `/` (or
  not a string) has no known family and gives `nil`. The judge, the gate and the packet all use
  this one function.
  """
  @spec family_of(term()) :: String.t() | nil
  def family_of(model) when is_binary(model) do
    case String.split(model, "/") do
      [_single] -> nil
      parts -> parts |> Enum.at(-2) |> String.downcase() |> blank_to_nil()
    end
  end

  def family_of(_), do: nil

  defp blank_to_nil(""), do: nil
  defp blank_to_nil(value), do: value
end
