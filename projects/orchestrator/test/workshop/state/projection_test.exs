defmodule Workshop.State.ProjectionTest do
  use ExUnit.Case

  alias Workshop.State.Projection

  # SPEC-H62:AC-2 — Projection rebuild equals incremental fold

  @test_task_id "test-task-123"

  # Property: rebuild equals incremental fold over random events (fixed seed)
  test "rebuild equals incremental fold over random events (fixed seed)" do
    # SPEC-H62:AC-2
    # Generate deterministic random events with fixed seed
    :rand.seed(:exsplus, {123, 456, 789})

    events =
      [
        %{
          event_id: 0,
          stream_id: "task:" <> @test_task_id,
          version: 0,
          type: "TaskCreated",
          payload: %{"task_id" => @test_task_id},
          trace_id: nil,
          span_id: nil,
          actor: "system",
          payload_hash: "hash_0",
          created_at: "2024-01-01T00:00:00Z"
        }
      ] ++
        (1..50
         |> Enum.map(fn event_id ->
           type = Enum.random(["TaskStateChanged", "TaskAttemptIncremented", "OtherEvent"])

           payload =
             case type do
               "TaskStateChanged" -> %{"state" => "state_#{event_id}"}
               "TaskAttemptIncremented" -> %{"increment" => 1}
               _ -> %{}
             end

           %{
             event_id: event_id,
             stream_id: "task:" <> @test_task_id,
             version: event_id,
             type: type,
             payload: payload,
             trace_id: nil,
             span_id: nil,
             actor: "system",
             payload_hash: "hash_#{event_id}",
             created_at: "2024-01-01T00:00:00Z"
           }
         end))

    folded = Enum.reduce(events, Projection.init(@test_task_id), &Projection.apply_event(&2, &1))
    rebuilt = Projection.rebuild(events)
    assert rebuilt == folded
  end

  # rebuild/1 with empty events returns init
  test "rebuild with empty events returns init view" do
    # SPEC-H62:AC-2
    rebuilt = Projection.rebuild([])
    assert rebuilt.task_id == "unknown"
    assert rebuilt.state == "task_ready"
    assert rebuilt.attempt == 0
    assert rebuilt.last_event_id == 0
    assert rebuilt.projection_version == 1
  end

  # SPEC-H62:AC-3 — Projection handles escalation events

  test "projection handles task.escalation_requested -> state :escalated" do
    events = [
      %{
        event_id: 0,
        stream_id: "task:test-1",
        version: 0,
        type: "TaskCreated",
        payload: %{"task_id" => "test-1"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_0",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 1,
        stream_id: "task:test-1",
        version: 1,
        type: "TaskStateChanged",
        payload: %{"state" => "task_ready"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_1",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 2,
        stream_id: "task:test-1",
        version: 2,
        type: "task.escalation_requested",
        payload: %{},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_2",
        created_at: "2024-01-01T00:00:00Z"
      }
    ]

    view = Projection.rebuild(events)
    assert view.state == "escalated"
  end

  test "projection handles task.resumed -> state :task_ready" do
    events = [
      %{
        event_id: 0,
        stream_id: "task:test-2",
        version: 0,
        type: "TaskCreated",
        payload: %{"task_id" => "test-2"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_0",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 1,
        stream_id: "task:test-2",
        version: 1,
        type: "TaskStateChanged",
        payload: %{"state" => "escalated"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_1",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 2,
        stream_id: "task:test-2",
        version: 2,
        type: "task.resumed",
        payload: %{},
        trace_id: nil,
        span_id: nil,
        actor: "human",
        payload_hash: "hash_2",
        created_at: "2024-01-01T00:00:00Z"
      }
    ]

    view = Projection.rebuild(events)
    assert view.state == "task_ready"
  end

  test "projection handles task.closed -> state :closed" do
    events = [
      %{
        event_id: 0,
        stream_id: "task:test-3",
        version: 0,
        type: "TaskCreated",
        payload: %{"task_id" => "test-3"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_0",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 1,
        stream_id: "task:test-3",
        version: 1,
        type: "TaskStateChanged",
        payload: %{"state" => "escalated"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "hash_1",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 2,
        stream_id: "task:test-3",
        version: 2,
        type: "task.closed",
        payload: %{},
        trace_id: nil,
        span_id: nil,
        actor: "human",
        payload_hash: "hash_2",
        created_at: "2024-01-01T00:00:00Z"
      }
    ]

    view = Projection.rebuild(events)
    assert view.state == "closed"
  end
end
