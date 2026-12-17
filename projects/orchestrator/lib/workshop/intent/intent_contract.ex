defmodule Workshop.Intent.IntentContract do
  @moduledoc """
  Pure intent contract — goal, users, context, constraints, success, non-goals,
  assumptions, and open questions (each with `blocking: bool`, `answer`).

  `understood?/1` returns `false` while any blocking question lacks an answer.
  Only when all blocking questions are answered is `intent.understood` emitted
  (ADR-H12 §1).

  No model calls; this is pure data validation.
  """

  @type open_question :: %{
          id: String.t(),
          question: String.t(),
          blocking: boolean(),
          answer: String.t() | nil
        }

  @type t :: %__MODULE__{
          goal: String.t(),
          users: [String.t()],
          context: String.t(),
          constraints: [String.t()],
          success: [String.t()],
          non_goals: [String.t()],
          assumptions: [String.t()],
          open_questions: [open_question()]
        }

  @enforce_keys [
    :goal,
    :users,
    :context,
    :constraints,
    :success,
    :non_goals,
    :assumptions,
    :open_questions
  ]
  defstruct @enforce_keys

  @spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]}
  def new(params) do
    required = @enforce_keys
    missing = Enum.reject(required, &Map.has_key?(params, &1))

    if missing == [] do
      {:ok, struct(__MODULE__, params)}
    else
      {:error, :missing_fields, missing}
    end
  end

  @spec understood?(t()) :: boolean()
  def understood?(contract) do
    contract.open_questions
    |> Enum.all?(fn q ->
      not q.blocking or (q.answer != nil and q.answer != "")
    end)
  end

  @spec blocking_unanswered(t()) :: [open_question()]
  def blocking_unanswered(contract) do
    Enum.filter(contract.open_questions, fn q ->
      q.blocking and (q.answer == nil or q.answer == "")
    end)
  end

  @spec validate_open_questions(t()) :: {:ok, :valid} | {:error, :invalid_questions, [String.t()]}
  def validate_open_questions(contract) do
    errors =
      contract.open_questions
      |> Enum.with_index()
      |> Enum.flat_map(fn {q, idx} ->
        cond do
          not is_binary(q.id) or q.id == "" ->
            ["question[#{idx}].id: required non-empty string"]

          not is_binary(q.question) or q.question == "" ->
            ["question[#{idx}].question: required non-empty string"]

          not is_boolean(q.blocking) ->
            ["question[#{idx}].blocking: required boolean"]

          q.answer != nil and not is_binary(q.answer) ->
            ["question[#{idx}].answer: must be string or nil"]

          true ->
            []
        end
      end)

    if errors == [] do
      {:ok, :valid}
    else
      {:error, :invalid_questions, errors}
    end
  end
end
