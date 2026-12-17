defmodule Workshop.Tasks.Policy do
  @moduledoc """
  Pure retry/timeout/escalation policy by risk class.

  Caps (SPEC-H62 §5, §8):
    low      — 3 attempts, 30 min wall budget
    medium   — 2 attempts, 60 min wall budget
    high     — requires `approved_by` before effect, then 1 attempt, 60 min wall budget
    critical — never runs without approval (escalates immediately)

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
    Map.get(view, :risk_class, :medium)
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
    %{attempts: 0, wall_minutes: 0, requires_approval: true}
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
      # Cancelled is always terminal :failed regardless of risk class or caps
      outcome == :cancelled ->
        :failed

      # Critical never runs without approval; if it reaches here without approval, escalate
      rc == :critical and not approved?(view) ->
        :escalate

      # High requires approval before the effect
      rc == :high and not approved?(view) ->
        :escalate

      # Check wall budget exceeded
      wall_min >= c.wall_minutes ->
        :escalate

      # Check attempt cap exceeded (attempt is 0-based, caps.attempts is max attempts)
      attempt >= c.attempts ->
        :escalate

      # Success is terminal :done
      outcome == :success ->
        :done

      # Failure or timeout -> retry (within caps)
      outcome in [:failure, :timeout] ->
        :retry

      # Fallback (should not reach)
      true ->
        :escalate
    end
  end

  @spec timeout_ms(risk_class()) :: pos_integer()
  def timeout_ms(:low) do
    # 30 min
    30 * 60 * 1000
  end

  def timeout_ms(:medium) do
    # 60 min
    60 * 60 * 1000
  end

  def timeout_ms(:high) do
    # 60 min
    60 * 60 * 1000
  end

  def timeout_ms(:critical) do
    # 60 min (never used, but defined for completeness)
    60 * 60 * 1000
  end
end
