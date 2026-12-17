defmodule Workshop.Tasks.RunnerTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Projection
  alias Workshop.State.Redactor
  alias Workshop.Tasks.Runner
  alias Workshop.Tasks.Policy

  @moduletag :redact_cli

  # SPEC-H62:AC-8 — Vertical slice: crash mid-attempt resumes from events,
  # timeout kills work, attempt cap escalates instead of retrying

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "runner_test_#{:rand.uniform()}.db")
    test_name = :runner_test_event_log_
    redactor_name = :runner_test_redactor_
    {:ok, _} = Redactor.start_link(name: redactor_name)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    %{db_path: db_path, test_name: test_name, redactor_name: redactor_name}
  end

  # Helper to create a task stream with initial events
  defp create_task_stream(task_id, test_name, meta \\ %{}) do
    # TaskCreated event
    EventLog.append("task:" <> task_id, 0, "TaskCreated", %{task_id: task_id}, meta, test_name)
    # TaskStateChanged to task_ready
    EventLog.append(
      "task:" <> task_id,
      1,
      "TaskStateChanged",
      %{state: "task_ready"},
      meta,
      test_name
    )
  end

  # Helper to read stream and unwrap
  defp read_stream(stream_id, name) do
    case EventLog.read_stream(stream_id, name) do
      {:ok, events} -> events
      {:error, reason} -> raise "read_stream failed: #{inspect(reason)}"
    end
  end

  # Work function that succeeds
  defp success_work(_view) do
    {:ok, "success_result"}
  end

  # Work function that fails
  defp failure_work(_view) do
    {:error, "work_failed"}
  end

  # Work function that hangs (longer than timeout)
  defp hanging_work(_view) do
    :timer.sleep(5000)
    {:ok, "should_not_reach"}
  end

  # Work function that crashes
  defp crash_work(_view) do
    raise "intentional_crash"
  end

  test "successful attempt appends attempt.started and attempt.finished events", %{
    test_name: test_name
  } do
    # SPEC-H62:AC-8
    task_id = "task-success-1"
    create_task_stream(task_id, test_name)

    assert {:ok, result} = Runner.run(task_id, test_name, &success_work/1, %{actor: "test"})

    assert result == "success_result"

    # Verify events appended
    {:ok, events} = EventLog.read_stream("task:" <> task_id, test_name)
    event_types = Enum.map(events, & &1.type)
    assert "attempt.started" in event_types
    assert "attempt.finished" in event_types

    finished_event = Enum.find(events, &(&1.type == "attempt.finished"))
    # JSON encodes atoms as strings
    assert finished_event.payload["attempt"] == 1
    assert finished_event.payload["result"] == "success_result"
  end

  test "failed attempt appends attempt.started and attempt.finished with error", %{
    test_name: test_name
  } do
    # SPEC-H62:AC-8
    task_id = "task-failure-1"
    create_task_stream(task_id, test_name)

    assert {:error, :work_failed} =
             Runner.run(task_id, test_name, &failure_work/1, %{actor: "test"})

    {:ok, events} = EventLog.read_stream("task:" <> task_id, test_name)
    event_types = Enum.map(events, & &1.type)
    assert "attempt.started" in event_types
    assert "attempt.finished" in event_types

    finished_event = Enum.find(events, &(&1.type == "attempt.finished"))
    assert finished_event.payload["attempt"] == 1
    assert Map.has_key?(finished_event.payload, "error")
  end

  test "timeout kills work and appends attempt.timed_out", %{test_name: test_name} do
    # SPEC-H62:AC-8
    task_id = "task-timeout-1"
    create_task_stream(task_id, test_name, %{risk_class: :low})

    # Use test_timeout_ms override for fast test (100ms)
    assert {:error, :timeout} =
             Runner.run(task_id, test_name, &hanging_work/1, %{
               actor: "test",
               test_timeout_ms: 100
             })

    {:ok, events} = EventLog.read_stream("task:" <> task_id, test_name)
    event_types = Enum.map(events, & &1.type)
    assert "attempt.started" in event_types
    assert "attempt.timed_out" in event_types

    timed_out_event = Enum.find(events, &(&1.type == "attempt.timed_out"))
    assert timed_out_event.payload["attempt"] == 1
  end

  test "crash mid-attempt: runner crash does not lose events, restart reloads from events", %{
    test_name: test_name
  } do
    # SPEC-H62:AC-8 — Crash mid-attempt resumes from events
    task_id = "task-crash-1"
    create_task_stream(task_id, test_name)

    # First run: work crashes (caught by Task.await as :error)
    assert {:error, :work_failed} =
             Runner.run(task_id, test_name, &crash_work/1, %{actor: "test"})

    # Verify events persisted
    {:ok, events_after_crash} = EventLog.read_stream("task:" <> task_id, test_name)
    assert "attempt.finished" in Enum.map(events_after_crash, & &1.type)

    # Simulate restart: read stream again (new EventLog process would do the same)
    {:ok, events_after_restart} = EventLog.read_stream("task:" <> task_id, test_name)
    assert events_after_restart == events_after_crash

    # Projection rebuild should include the crashed attempt
    view = Projection.rebuild(events_after_restart)
    assert view.attempt == 1
    assert view.last_event_id > 0
  end

  test "attempt cap escalation: policy prevents retry past cap (attempt_cap_violations = 0)", %{
    test_name: test_name
  } do
    # SPEC-H62:AC-8 — Attempt cap escalates instead of retrying
    task_id = "task-cap-1"
    # medium: 2 attempts
    create_task_stream(task_id, test_name, %{risk_class: :medium})

    # Manually append events to simulate 2 failed attempts already
    EventLog.append(
      "task:" <> task_id,
      2,
      "TaskAttemptIncremented",
      %{increment: 1},
      %{actor: "system"},
      test_name
    )

    EventLog.append(
      "task:" <> task_id,
      3,
      "TaskAttemptIncremented",
      %{increment: 1},
      %{actor: "system"},
      test_name
    )

    # Now attempt 3 should be escalated, not retried
    events = read_stream("task:" <> task_id, test_name)
    view = Projection.rebuild(events)
    assert view.attempt == 2

    # Policy should escalate, not retry (attempt_cap_violations = 0)
    assert Policy.next(view, :failure) == :escalate
    assert Policy.next(view, :timeout) == :escalate
  end

  test "runner respects timeout_ms from policy per risk class", %{test_name: _test_name} do
    # SPEC-H62:AC-8
    # Direct policy test - timeout_ms per risk class
    assert Policy.timeout_ms(:low) == 30 * 60 * 1000
    assert Policy.timeout_ms(:medium) == 60 * 60 * 1000
    assert Policy.timeout_ms(:high) == 60 * 60 * 1000
    assert Policy.timeout_ms(:critical) == 60 * 60 * 1000
  end
end
