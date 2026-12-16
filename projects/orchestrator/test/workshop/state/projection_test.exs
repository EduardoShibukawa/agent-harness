defmodule Workshop.State.ProjectionTest do
  use ExUnit.Case

  alias Workshop.State.Projection

  # SPEC-H62:AC-2 — Projection rebuild equals incremental fold

  @test_task_id "test-task-123"

  # apply_event/2: TaskStateChanged updates state
  test "apply_event updates state on TaskStateChanged event", _ do
    # SPEC-H62:AC-2
    view = Projection.init(@test_task_id)

    event = %{
      event_id: 1,
      stream_id: "task:" <> @test_task_id,
      version: 1,
      type: "TaskStateChanged",
      payload: %{"state" => "running"},
      trace_id: nil,
      span_id: nil,
      actor: "system",
      payload_hash: "hash1",
      created_at: "2024-01-01T00:00:00Z"
    }

    new_view = Projection.apply_event(view, event)

    assert new_view.state == "running"
    assert new_view.last_event_id == 1
    assert new_view.projection_version == 2
    assert new_view.attempt == 0
  end

  # apply_event/2: TaskAttemptIncremented increments attempt
  test "apply_event increments attempt on TaskAttemptIncremented event", _ do
    # SPEC-H62:AC-2
    view = Projection.init(@test_task_id)

    event = %{
      event_id: 2,
      stream_id: "task:" <> @test_task_id,
      version: 2,
      type: "TaskAttemptIncremented",
      payload: %{"increment" => 1},
      trace_id: nil,
      span_id: nil,
      actor: "system",
      payload_hash: "hash2",
      created_at: "2024-01-01T00:00:01Z"
    }

    new_view = Projection.apply_event(view, event)

    assert new_view.attempt == 1
    assert new_view.last_event_id == 2
    assert new_view.projection_version == 2
  end

  # apply_event/2: unknown event type leaves view unchanged (except last_event_id)
  test "apply_event ignores unknown event type", _ do
    # SPEC-H62:AC-2
    view = Projection.init(@test_task_id)

    event = %{
      event_id: 3,
      stream_id: "task:" <> @test_task_id,
      version: 3,
      type: "UnknownEvent",
      payload: %{},
      trace_id: nil,
      span_id: nil,
      actor: "system",
      payload_hash: "hash3",
      created_at: "2024-01-01T00:00:02Z"
    }

    new_view = Projection.apply_event(view, event)

    assert new_view.state == "task_ready"
    assert new_view.attempt == 0
    assert new_view.last_event_id == 3
    assert new_view.projection_version == 1
  end

  # apply_event/2: different stream_id leaves view unchanged
  test "apply_event ignores events from different stream", _ do
    # SPEC-H62:AC-2
    view = Projection.init(@test_task_id)

    event = %{
      event_id: 4,
      stream_id: "task:other-task",
      version: 1,
      type: "TaskStateChanged",
      payload: %{"state" => "running"},
      trace_id: nil,
      span_id: nil,
      actor: "system",
      payload_hash: "hash4",
      created_at: "2024-01-01T00:00:03Z"
    }

    new_view = Projection.apply_event(view, event)

    assert new_view == view
  end

  # rebuild/1 replays read_all from 0
  test "rebuild equals incremental fold", _ do
    # SPEC-H62:AC-2
    events = [
      %{
        event_id: 1,
        stream_id: "task:" <> @test_task_id,
        version: 1,
        type: "TaskCreated",
        payload: %{"task_id" => @test_task_id},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "h1",
        created_at: "2024-01-01T00:00:00Z"
      },
      %{
        event_id: 2,
        stream_id: "task:" <> @test_task_id,
        version: 2,
        type: "TaskStateChanged",
        payload: %{"state" => "running"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "h2",
        created_at: "2024-01-01T00:00:01Z"
      },
      %{
        event_id: 3,
        stream_id: "task:" <> @test_task_id,
        version: 3,
        type: "TaskAttemptIncremented",
        payload: %{"increment" => 1},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "h3",
        created_at: "2024-01-01T00:00:02Z"
      },
      %{
        event_id: 4,
        stream_id: "task:" <> @test_task_id,
        version: 4,
        type: "TaskStateChanged",
        payload: %{"state" => "verifying"},
        trace_id: nil,
        span_id: nil,
        actor: "system",
        payload_hash: "h4",
        created_at: "2024-01-01T00:00:03Z"
      }
    ]

    # Incremental fold
    folded = Enum.reduce(events, Projection.init(@test_task_id), &Projection.apply_event(&2, &1))

    # Rebuild from scratch
    rebuilt = Projection.rebuild(events)

    assert rebuilt == folded
    assert rebuilt.task_id == @test_task_id
    assert rebuilt.state == "verifying"
    assert rebuilt.attempt == 1
    assert rebuilt.last_event_id == 4
    # 3 state changes + initial
    assert rebuilt.projection_version == 4
  end

  # rebuild/1 with empty events returns init
  test "rebuild with empty events returns init view", _ do
    # SPEC-H62:AC-2
    rebuilt = Projection.rebuild([])
    assert rebuilt.task_id == "unknown"
    assert rebuilt.state == "task_ready"
    assert rebuilt.attempt == 0
    assert rebuilt.last_event_id == 0
    assert rebuilt.projection_version == 1
  end
end
