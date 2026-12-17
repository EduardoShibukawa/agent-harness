defmodule Workshop.Intent.IntentContract do
  @moduledoc "Pure intent contract with goal, users, context, constraints, success, non_goals, assumptions, open_questions (blocking, answer). understood?/1 false while any blocking unanswered."

  @type q :: %{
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
          open_questions: [q()]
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
  @derive {JSON.Encoder,
           only: [
             :goal,
             :users,
             :context,
             :constraints,
             :success,
             :non_goals,
             :assumptions,
             :open_questions
           ]}
  defstruct @enforce_keys

  @spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]}
  def new(p),
    do:
      (
        m = Enum.reject(@enforce_keys, &Map.has_key?(p, &1))
        if m == [], do: {:ok, struct(__MODULE__, p)}, else: {:error, :missing_fields, m}
      )

  @spec understood?(t()) :: boolean()
  def understood?(c),
    do:
      Enum.all?(c.open_questions, fn q ->
        not q.blocking or (q.answer != nil and q.answer != "")
      end)

  @spec blocking_unanswered(t()) :: [q()]
  def blocking_unanswered(c),
    do:
      Enum.filter(c.open_questions, fn q -> q.blocking and (q.answer == nil or q.answer == "") end)
end
