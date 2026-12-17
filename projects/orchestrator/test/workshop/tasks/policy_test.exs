defmodule Workshop.Tasks.PolicyTest do
  use ExUnit.Case

  alias Workshop.Tasks.Policy
  alias Workshop.State.Projection

  # SPEC-H62:AC-1 — Workflow roles, states, owners, bounded retries, terminal states
  # SPEC-H62:AC-8 — Vertical slice: bounded retry/timeout, attempt-cap escalation

  @test_task_id "test-task-policy"

  # Property table: risk_class × outcome → decision (bounded loop, fixed seed)
  test "policy decision table: risk_class × outcome → decision (fixed seed)" do
    # SPEC-H62:AC-1, AC-8
    :rand.seed(:exsplus, {42, 42, 42})

    # Decision table: {risk_class, approved?, attempt, wall_min, outcome} → expected_decision
    table = [
      # low: 3 attempts, 30 min, no approval needed
      {{:low, false, 0, 0, :success}, :done},
      {{:low, false, 0, 0, :failure}, :retry},
      {{:low, false, 0, 0, :timeout}, :retry},
      # attempt 2 (0-based) < 3
      {{:low, false, 2, 0, :failure}, :retry},
      # attempt 3 >= 3
      {{:low, false, 3, 0, :failure}, :escalate},
      # wall budget exceeded
      {{:low, false, 0, 30, :failure}, :escalate},
      # wall budget exceeded even on success
      {{:low, false, 0, 30, :success}, :escalate},

      # medium: 2 attempts, 60 min, no approval needed
      {{:medium, false, 0, 0, :success}, :done},
      {{:medium, false, 0, 0, :failure}, :retry},
      {{:medium, false, 0, 0, :timeout}, :retry},
      # attempt 1 < 2
      {{:medium, false, 1, 0, :failure}, :retry},
      # attempt 2 >= 2
      {{:medium, false, 2, 0, :failure}, :escalate},
      # wall budget exceeded
      {{:medium, false, 0, 60, :failure}, :escalate},

      # high: 1 attempt, 60 min, REQUIRES approval
      # not approved
      {{:high, false, 0, 0, :success}, :escalate},
      # not approved
      {{:high, false, 0, 0, :failure}, :escalate},
      # approved, 1 attempt (attempt 0 < 1 -> retry)
      {{:high, true, 0, 0, :success}, :done},
      # approved, attempt 0 < 1 -> retry
      {{:high, true, 0, 0, :failure}, :retry},
      # attempt 1 >= 1 -> escalate
      {{:high, true, 1, 0, :failure}, :escalate},
      # wall budget exceeded
      {{:high, true, 0, 60, :failure}, :escalate},

      # critical: NEVER runs without approval, 0 attempts
      {{:critical, false, 0, 0, :success}, :escalate},
      {{:critical, false, 0, 0, :failure}, :escalate},
      # approved but 0 attempts
      {{:critical, true, 0, 0, :success}, :escalate},
      {{:critical, true, 0, 0, :failure}, :escalate}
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
             "risk_class=#{rc}, approved=#{approved}, attempt=#{attempt}, wall_min=#{wall_min}, outcome=#{outcome}: expected #{expected}, got #{actual}"
    end)
  end

  # cancelled outcome always goes to :failed (terminal)
  test "cancelled outcome always returns :failed" do
    # SPEC-H62:AC-1
    Enum.each([:low, :medium, :high, :critical], fn rc ->
      view = base_view() |> Map.put(:risk_class, rc)
      assert Policy.next(view, :cancelled) == :failed
    end)
  end

  # timeout_ms returns correct values per risk class
  test "timeout_ms returns correct milliseconds per risk class" do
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
    assert Policy.caps(:critical) == %{attempts: 0, wall_minutes: 0, requires_approval: true}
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
