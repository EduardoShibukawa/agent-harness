defmodule Workshop.Tasks.PolicyTest do
  use ExUnit.Case

  alias Workshop.Tasks.Policy

  # SPEC-H62:AC-1 — Workflow roles, states, owners, bounded retries, terminal states
  # SPEC-H62:AC-8 — Vertical slice: bounded retry/timeout, attempt-cap escalation

  @test_task_id "test-task-policy"

  # Decision table per coordinator review:
  # low, 3rd attempt SUCCEEDS -> :done
  # medium, SUCCESS after 61 min -> :done (success never escalated, caps limit retries not completion)
  # missing risk_class, attempt fails -> :escalate (unknown is high, fail closed)
  # critical APPROVED, 1st attempt succeeds -> :done
  # low 1st failure -> :retry
  # low 3rd failure -> :escalate
  # high unapproved -> :escalate
  # high approved 1st failure -> :escalate (1 attempt)
  # cancelled -> :failed
  test "policy decision table (fixed seed)" do
    # SPEC-H62:AC-1, AC-8
    :rand.seed(:exsplus, {42, 42, 42})

    table = [
      # Coordinator-probed cases
      # low, 3rd attempt (0-based=2) SUCCEEDS
      {{:low, false, 2, 0, :success}, :done},
      # medium, SUCCESS after 61 min
      {{:medium, false, 0, 61, :success}, :done},
      # missing risk_class -> :high default, fail closed
      {{nil, false, 0, 0, :failure}, :escalate},
      # critical APPROVED, 1st attempt succeeds
      {{:critical, true, 0, 0, :success}, :done},

      # Additional required rows
      # low 1st failure (attempt=1 completed) -> :retry
      {{:low, false, 1, 0, :failure}, :retry},
      # low after 3 failures (attempt=3 completed >= cap=3) -> :escalate
      {{:low, false, 3, 0, :failure}, :escalate},
      # high unapproved -> :escalate
      {{:high, false, 0, 0, :failure}, :escalate},
      # high approved 1st failure (attempt=1 completed, cap=1) -> :escalate
      {{:high, true, 1, 0, :failure}, :escalate},
      # cancelled -> :failed
      {{:low, false, 0, 0, :cancelled}, :failed}
    ]

    Enum.each(table, fn {{rc, approved, attempt, wall_min, outcome}, expected} ->
      view =
        base_view()
        |> Map.put(:risk_class, rc)
        |> Map.put(:approved_by, if(approved, do: "human", else: nil))
        |> Map.put(:attempt, attempt)
        |> Map.put(:wall_elapsed_minutes, wall_min)

      actual = Policy.next(view, outcome)

      assert actual == expected,
             "risk_class=#{inspect(rc)}, approved=#{approved}, attempt=#{attempt}, wall_min=#{wall_min}, outcome=#{outcome}: expected #{expected}, got #{actual}"
    end)
  end

  # Fixed-seed property: a :success outcome is never :escalate for any risk/attempt/elapsed
  test "success is never escalated (fixed seed property)" do
    # SPEC-H62:AC-1, AC-8
    :rand.seed(:exsplus, {123, 456, 789})

    risk_classes = [:low, :medium, :high, :critical]
    approvals = [true, false]
    attempts = 0..5
    wall_mins = [0, 10, 30, 60, 90, 120]

    for rc <- risk_classes,
        approved <- approvals,
        attempt <- attempts,
        wall_min <- wall_mins do
      view =
        base_view()
        |> Map.put(:risk_class, rc)
        |> Map.put(:approved_by, if(approved, do: "human", else: nil))
        |> Map.put(:attempt, attempt)
        |> Map.put(:wall_elapsed_minutes, wall_min)

      assert Policy.next(view, :success) == :done,
             "success escalated for rc=#{rc}, approved=#{approved}, attempt=#{attempt}, wall_min=#{wall_min}"
    end
  end

  # timeout_ms derives from caps
  test "timeout_ms derives from caps.wall_minutes" do
    # SPEC-H62:AC-8
    assert Policy.timeout_ms(:low) == 30 * 60 * 1000
    assert Policy.timeout_ms(:medium) == 60 * 60 * 1000
    assert Policy.timeout_ms(:high) == 60 * 60 * 1000
    assert Policy.timeout_ms(:critical) == 60 * 60 * 1000
  end

  # caps/1 returns correct structure per risk class
  test "caps/1 returns correct caps per risk class" do
    # SPEC-H62:AC-1, AC-8
    assert Policy.caps(:low) == %{attempts: 3, wall_minutes: 30, requires_approval: false}
    assert Policy.caps(:medium) == %{attempts: 2, wall_minutes: 60, requires_approval: false}
    assert Policy.caps(:high) == %{attempts: 1, wall_minutes: 60, requires_approval: true}
    assert Policy.caps(:critical) == %{attempts: 1, wall_minutes: 60, requires_approval: true}
  end

  # risk_class default is :high (fail closed)
  test "risk_class defaults to :high for unknown" do
    view = base_view() |> Map.delete(:risk_class)
    assert Policy.risk_class(view) == :high
  end

  # SPEC-H63:AC-5 — promotion requires measured evidence and sufficient sample, not a demo.
  # SPEC-H61:AC-4 — autonomy L1-L4 tied to risk class and measured outcomes
  # SPEC-H61:AC-3 — high/critical never auto-merge; human approval required
  test "autonomy and auto_merge follow the risk/evidence decision table" do
    sufficient = [l3_allowed: true, regret_free_merge_rate: 0.96, sample_size: 40]
    low_rate = [l3_allowed: true, regret_free_merge_rate: 0.50, sample_size: 40]
    small_sample = [l3_allowed: true, regret_free_merge_rate: 0.99, sample_size: 3]
    flag_off = [l3_allowed: false, regret_free_merge_rate: 0.99, sample_size: 400]

    table = [
      {:critical, [], :l1},
      {:critical, sufficient, :l1},
      {:high, sufficient, :l2},
      {:medium, sufficient, :l2},
      {:low, [], :l2},
      {:low, flag_off, :l2},
      {:low, low_rate, :l2},
      {:low, small_sample, :l2},
      {:low, [l3_allowed: true, regret_free_merge_rate: 0.99], :l2},
      {:low, [l3_allowed: true, sample_size: 400], :l2},
      {:low, sufficient, :l3},
      {:l4, sufficient, {:error, :L4_HARD_OFF}},
      {:unknown, sufficient, :l1},
      {nil, sufficient, :l1}
    ]

    Enum.each(table, fn {risk, opts, expected} ->
      assert Policy.autonomy(risk, opts) == expected,
             "autonomy(#{inspect(risk)}, #{inspect(opts)}): expected #{inspect(expected)}"

      assert Policy.auto_merge?(risk, opts) == (expected == :l3),
             "auto_merge?(#{inspect(risk)}, #{inspect(opts)}) must track :l3"
    end)
  end

  # SPEC-H61:AC-3, AC-4 — fixed-seed property: auto-merge only for low risk at L3
  test "auto_merge? implies low risk and :l3 (fixed seed property)" do
    :rand.seed(:exsplus, {7, 7, 7})

    risks = [:low, :medium, :high, :critical, :l4, :unknown, nil]

    for _ <- 1..200 do
      risk = Enum.random(risks)

      opts = [
        l3_allowed: Enum.random([true, false]),
        regret_free_merge_rate: :rand.uniform(),
        sample_size: :rand.uniform(100)
      ]

      if Policy.auto_merge?(risk, opts) do
        assert risk == :low
        assert Policy.autonomy(risk, opts) == :l3
      end
    end
  end

  # SPEC-H64:AC-3 — kill switch, rate limits and audit sampling gate auto-merge.
  test "auto_merge? honors kill switch and rate limit; audit sampling is deterministic" do
    ok = [l3_allowed: true, regret_free_merge_rate: 0.96, sample_size: 40]
    assert Policy.auto_merge?(:low, ok)
    refute Policy.auto_merge?(:low, Keyword.put(ok, :kill_switch, true))
    refute Policy.auto_merge?(:low, Keyword.put(ok, :rate_limit_exceeded, true))
    refute Policy.auto_merge?(:low, ok ++ [max_merges_per_hour: 5, merges_last_hour: 5])
    assert Policy.auto_merge?(:low, ok ++ [max_merges_per_hour: 5, merges_last_hour: 4])
    refute Policy.audit_required?("merge-1", 0.0)
    assert Policy.audit_required?("merge-1", 1.0)
    assert Policy.audit_required?("merge-1", 0.1) == Policy.audit_required?("merge-1", 0.1)
  end

  defp base_view do
    %{
      task_id: @test_task_id,
      state: "task_ready",
      attempt: 0,
      last_event_id: 0,
      projection_version: 1,
      risk_class: :medium,
      approved_by: nil,
      wall_elapsed_minutes: 0
    }
  end
end
