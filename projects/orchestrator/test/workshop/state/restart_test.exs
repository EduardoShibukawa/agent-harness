defmodule Workshop.State.RestartTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Projection
  alias Workshop.State.Redactor

  @moduletag :redact_cli

  # SPEC-H62:AC-2 — Kill/restart loses no acknowledged event (lost_ack_events = 0)

  setup_all do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "workshop_restart_test_#{:rand.uniform()}.db")
    {:ok, _} = Redactor.start_link(name: :test_restart_redactor)

    {:ok, _} =
      EventLog.start_link(
        db_path: db_path,
        name: :test_restart,
        redactor_name: :test_restart_redactor
      )

    %{db_path: db_path}
  end

  # Kill/restart test: append N events, kill EventLog and Redactor, restart, all acknowledged events present, rebuilt view equals view before kill
  test "kill and restart loses no acknowledged events (lost_ack_events = 0)", %{db_path: db_path} do
    # SPEC-H62:AC-2
    stream_id = "task:restart-test-1"
    task_id = "restart-test-1"
    num_events = 10

    # Append N events with secrets that will be redacted
    for i <- 1..num_events do
      {:ok, _event} =
        EventLog.append(
          stream_id,
          i - 1,
          "TaskStateChanged",
          %{
            "state" => "state_#{i}",
            "task_id" => task_id,
            "secret" => "sk-live-secret#{i}1234567890"
          },
          %{actor: "test"},
          :test_restart
        )
    end

    # Read all events and build projection view before kill
    {:ok, all_events_before} = EventLog.read_stream(stream_id, :test_restart)

    view_before =
      Enum.reduce(all_events_before, Projection.init(task_id), &Projection.apply_event(&2, &1))

    # Kill the EventLog process
    pid = Process.whereis(:test_restart)
    assert pid
    Process.exit(pid, :kill)
    Process.monitor(pid)

    receive do
      {:DOWN, _ref, :process, ^pid, _reason} -> :ok
    after
      1000 -> flunk("EventLog process did not terminate")
    end

    # Kill the Redactor process
    redactor_pid = Process.whereis(:test_restart_redactor)

    if redactor_pid do
      Process.exit(redactor_pid, :kill)
      Process.monitor(redactor_pid)

      receive do
        {:DOWN, _ref, :process, ^redactor_pid, _reason} -> :ok
      after
        1000 -> flunk("Redactor process did not terminate")
      end
    end

    :timer.sleep(100)

    # Restart Redactor and EventLog with the same database
    {:ok, _} = Redactor.start_link(name: :test_restart_redactor)

    {:ok, _} =
      EventLog.start_link(
        db_path: db_path,
        name: :test_restart,
        redactor_name: :test_restart_redactor
      )

    # Read all events after restart
    {:ok, all_events_after} = EventLog.read_stream(stream_id, :test_restart)

    view_after =
      Enum.reduce(all_events_after, Projection.init(task_id), &Projection.apply_event(&2, &1))

    # Verify: every acknowledged event is present (lost_ack_events = 0)
    assert length(all_events_after) == num_events
    assert Enum.map(all_events_after, & &1.event_id) == Enum.map(all_events_before, & &1.event_id)

    # Verify: rebuilt view equals view before kill
    assert view_after == view_before
    assert view_after.last_event_id == num_events
    assert view_after.projection_version == num_events + 1
  end
end
