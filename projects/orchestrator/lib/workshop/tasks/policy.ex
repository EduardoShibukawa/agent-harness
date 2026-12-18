defmodule Workshop.Tasks.Policy do
  @moduledoc """
  Pure retry/timeout/escalation policy by risk class.

  Caps (SPEC-H62 §5, §8; SPEC-H65 §2.1 fail-closed):
    low      — 3 attempts, 30 min wall budget
    medium   — 2 attempts, 60 min wall budget
    high     — requires `approved_by` before effect, then 1 attempt, 60 min wall budget
    critical — requires `approved_by` before effect, then 1 attempt, 60 min wall budget

  `next/2` decides the next action given a task view and the last attempt outcome.
  No I/O, no side effects — pure decision function.
  """

  alias Workshop.State.Projection, as: Projection

  @type risk_class :: :low | :medium | :high | :critical

  @type attempt_outcome :: :success | :failure | :timeout | :cancelled

  @type decision :: :retry | :escalate | :done | :failed

  @type task_view :: Projection.task_view()

  @spec risk_class(task_view()) :: risk_class()
  def risk_class(view) do
    case Map.get(view, :risk_class) do
      nil -> :high
      rc -> rc
    end
  end

  @spec caps(risk_class()) :: %{
          attempts: pos_integer(),
          wall_minutes: pos_integer(),
          requires_approval: boolean()
        }
  def caps(:low) do
    %{attempts: 3, wall_minutes: 30, requires_approval: false}
  end

  def caps(:medium) do
    %{attempts: 2, wall_minutes: 60, requires_approval: false}
  end

  def caps(:high) do
    %{attempts: 1, wall_minutes: 60, requires_approval: true}
  end

  def caps(:critical) do
    %{attempts: 1, wall_minutes: 60, requires_approval: true}
  end

  @spec approved?(task_view()) :: boolean()
  def approved?(view) do
    Map.get(view, :approved_by, nil) != nil
  end

  @spec attempt_number(task_view()) :: non_neg_integer()
  def attempt_number(view) do
    Map.get(view, :attempt, 0)
  end

  @spec wall_elapsed_minutes(task_view()) :: non_neg_integer()
  def wall_elapsed_minutes(view) do
    Map.get(view, :wall_elapsed_minutes, 0)
  end

  @spec next(task_view(), attempt_outcome()) :: decision()
  def next(view, outcome) do
    rc = risk_class(view)
    c = caps(rc)
    attempt = attempt_number(view)
    wall_min = wall_elapsed_minutes(view)

    cond do
      outcome == :cancelled ->
        :failed

      outcome == :success ->
        :done

      rc in [:high, :critical] and not approved?(view) ->
        :escalate

      outcome in [:failure, :timeout] ->
        if attempt < c.attempts and wall_min < c.wall_minutes do
          :retry
        else
          :escalate
        end

      true ->
        # unknown outcome or unhandled case: fail closed
        :escalate
    end
  end

  @spec timeout_ms(risk_class()) :: pos_integer()
  def timeout_ms(rc) do
    caps(rc).wall_minutes * 60 * 1000
  end
end
