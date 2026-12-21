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

  Autonomy (SPEC-H61 §4.1, AC-3/AC-4): `autonomy/2` maps a risk class plus measured
  outcomes and explicit switches to L1-L4. Critical/high/medium never auto-merge; low
  reaches L3 only when the owner flag `l3_allowed` is true and measured evidence
  (`regret_free_merge_rate >= target`, `sample_size >= min_sample`) is sufficient.
  L4 is hard-off and an unknown risk class fails closed to L1.
  """

  alias Workshop.State.Projection, as: Projection

  @type risk_class :: :low | :medium | :high | :critical

  @type autonomy_level :: :l1 | :l2 | :l3 | :l4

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

  # Owner-tunable L3 floors (SPEC-H63 W2 targets): regret-free merge rate and sample.
  @l3_target 0.95
  @l3_min_sample 30

  @doc """
  Autonomy level (SPEC-H61 §4.1) for a risk class plus measured outcomes/switches.

  An unknown or missing risk class fails closed to `:l1`; `:l4` is hard-off and returns
  `{:error, :L4_HARD_OFF}`. `:low` reaches `:l3` only when `l3_allowed: true` and the
  measured outcomes are sufficient; otherwise `:l2`.
  """
  @spec autonomy(term(), keyword() | map()) :: autonomy_level() | {:error, :L4_HARD_OFF}
  def autonomy(risk, opts \\ []) do
    case risk do
      :critical -> :l1
      :high -> :l2
      :medium -> :l2
      :low -> if l3_eligible?(opts), do: :l3, else: :l2
      :l4 -> {:error, :L4_HARD_OFF}
      _unknown -> :l1
    end
  end

  @doc """
  True only for the `:low` risk class at autonomy `:l3` (auto-merge, SPEC-H64 §4).

  Never true for critical/high/medium, L4, or an unknown risk class.
  """
  @spec auto_merge?(term(), keyword() | map()) :: boolean()
  def auto_merge?(risk, opts \\ []) do
    autonomy(risk, opts) == :l3 and not kill_switch?(opts) and rate_limit_ok?(opts)
  end

  @doc """
  Deterministic audit sampling for low-risk auto-merges (SPEC-H64 §4.2).

  A rate of 1.0 audits every merge, 0.0 audits none; between them a stable hash
  of the merge id selects a fixed subset so audits are reproducible.
  """
  @spec audit_required?(String.t(), float()) :: boolean()
  def audit_required?(id, rate \\ 0.1) when is_binary(id) and is_number(rate) do
    cond do
      rate <= 0.0 -> false
      rate >= 1.0 -> true
      true -> :erlang.phash2(id, 1000) < round(rate * 1000)
    end
  end

  defp kill_switch?(opts), do: fetch_opt(opts, :kill_switch, false) == true

  defp rate_limit_ok?(opts) do
    exceeded = fetch_opt(opts, :rate_limit_exceeded, false) == true
    max = fetch_opt(opts, :max_merges_per_hour, nil)
    count = fetch_opt(opts, :merges_last_hour, nil)
    not exceeded and not (is_integer(max) and is_integer(count) and count >= max)
  end

  defp l3_eligible?(opts) do
    fetch_opt(opts, :l3_allowed, false) == true and outcome_sufficient?(opts)
  end

  defp outcome_sufficient?(opts) do
    rate = fetch_opt(opts, :regret_free_merge_rate, nil)
    size = fetch_opt(opts, :sample_size, nil)

    is_number(rate) and is_integer(size) and
      rate >= fetch_opt(opts, :target, @l3_target) and
      size >= fetch_opt(opts, :min_sample, @l3_min_sample)
  end

  defp fetch_opt(opts, key, default) when is_map(opts), do: Map.get(opts, key, default)
  defp fetch_opt(opts, key, default), do: Keyword.get(opts, key, default)
end
