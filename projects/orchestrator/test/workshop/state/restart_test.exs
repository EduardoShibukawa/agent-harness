defmodule Workshop.State.RestartTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Projection
  alias Workshop.State.Redactor

  # SPEC-H62:AC-2 — Kill/restart loses no acknowledged event (lost_ack_events = 0)

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "workshop_restart_test_#{:rand.uniform()}.db")
    # {:rand.uniform()}
    test_name = :test_restart_
    # {:rand.uniform()}
    redactor_name = :test_restart_redactor_
    {:ok, redactor_pid} = Redactor.start_link(name: redactor_name, test_mode: true)

    {:ok, event_log_pid} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    # Unlink from both to avoid being killed when they exit
    Process.unlink(redactor_pid)
    Process.unlink(event_log_pid)
    %{db_path: db_path, test_name: test_name, redactor_name: redactor_name}
  end

  # Restart test: start app, append N events, kill EventLog process and app,
  # restart; every acknowledged event is present and rebuilt view equals view before kill
  test "kill and restart loses no acknowledged events (lost_ack_events = 0)", %{
    db_path: db_path,
    test_name: test_name,
    redactor_name: redactor_name
  } do
    # SPEC-H62:AC-2
    stream_id = "task:restart-test-1"
    task_id = "restart-test-1"
    num_events = 10

    # Start the app and append N events
    _events_appended =
      for i <- 1..num_events do
        {:ok, event} =
          EventLog.append(
            stream_id,
            i - 1,
            "TaskStateChanged",
            %{"state" => "state_#{i}", "task_id" => task_id},
            %{actor: "test"},
            test_name
          )

        event
      end

    # Read all events and build projection view before kill
    {:ok, all_events_before} = EventLog.read_stream(stream_id, test_name)

    view_before =
      Enum.reduce(all_events_before, Projection.init(task_id), &Projection.apply_event(&2, &1))

    # Kill the EventLog process
    pid = Process.whereis(test_name)
    assert pid
    Process.exit(pid, :kill)

    # Wait for process to die
    Process.monitor(pid)

    receive do
      {:DOWN, _ref, :process, ^pid, _reason} -> :ok
    after
      1000 -> flunk("EventLog process did not terminate")
    end

    # Give some time for cleanup
    :timer.sleep(100)

    # Kill the Redactor before restarting
    redactor_pid = Process.whereis(redactor_name)

    if redactor_pid do
      Process.exit(redactor_pid, :kill)
      Process.monitor(redactor_pid)

      receive do
        {:DOWN, _ref, :process, ^redactor_pid, _reason} -> :ok
      after
        1000 -> flunk("Redactor process did not terminate")
      end
    end

    # Restart the Redactor and EventLog with the same database
    {:ok, _} = Redactor.start_link(name: redactor_name, test_mode: true)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    # Read all events after restart
    {:ok, all_events_after} = EventLog.read_stream(stream_id, test_name)

    view_after =
      Enum.reduce(all_events_after, Projection.init(task_id), &Projection.apply_event(&2, &1))

    # Verify: every acknowledged event is present (lost_ack_events = 0)
    assert length(all_events_after) == num_events
    assert Enum.map(all_events_after, & &1.event_id) == Enum.map(all_events_before, & &1.event_id)

    # Verify: rebuilt view equals view before kill
    assert view_after == view_before
    assert view_after.last_event_id == num_events
    # initial + N state changes
    assert view_after.projection_version == num_events + 1
  end

  # Test with trace_id and span_id preserved across restart
  test "trace_id and span_id preserved across restart", %{
    db_path: db_path,
    test_name: test_name,
    redactor_name: redactor_name
  } do
    # SPEC-H62:AC-2
    stream_id = "task:trace-test-1"
    trace_id = "00-abc123def456-7890abcd-01"
    span_id = "span-12345"

    {:ok, event} =
      EventLog.append(
        stream_id,
        0,
        "TracedEvent",
        %{"data" => "test"},
        %{trace_id: trace_id, span_id: span_id, actor: "test"},
        test_name
      )

    assert event.trace_id == trace_id
    assert event.span_id == span_id

    # Kill and restart
    pid = Process.whereis(test_name)
    Process.exit(pid, :kill)
    Process.monitor(pid)

    receive do
      {:DOWN, _ref, :process, ^pid, _reason} -> :ok
    after
      1000 -> flunk("EventLog process did not terminate")
    end

    :timer.sleep(100)

    # Kill the Redactor before restarting
    redactor_pid = Process.whereis(redactor_name)

    if redactor_pid do
      Process.exit(redactor_pid, :kill)
      Process.monitor(redactor_pid)

      receive do
        {:DOWN, _ref, :process, ^redactor_pid, _reason} -> :ok
      after
        1000 -> flunk("Redactor process did not terminate")
      end
    end

    {:ok, _} = Redactor.start_link(name: redactor_name, test_mode: true)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    {:ok, [read_event]} = EventLog.read_stream(stream_id, test_name)
    assert read_event.trace_id == trace_id
    assert read_event.span_id == span_id
  end

  # Test payload_hash consistency after restart
  test "payload_hash matches redacted payload after restart", %{
    db_path: db_path,
    test_name: test_name,
    redactor_name: redactor_name
  } do
    # SPEC-H62:AC-2
    stream_id = "task:hash-test-1"
    # This payload contains a canary secret that should be redacted (string keys)
    payload = %{
      "api_key" => "sk-live-testsecret1234567890",
      "normal" => "data"
    }

    {:ok, event} =
      EventLog.append(
        stream_id,
        0,
        "PayloadHashTest",
        payload,
        %{actor: "test"},
        test_name
      )

    # Verify the stored payload is redacted
    refute Map.get(event.payload, "api_key") == "sk-live-testsecret1234567890"
    assert Map.get(event.payload, "api_key") =~ ~r/\[REDACTED_/
    assert Map.get(event.payload, "normal") == "data"

    # Verify payload_hash matches the redacted payload JSON
    stored_hash = event.payload_hash
    redacted_json = JSON.encode!(event.payload)

    expected_hash =
      :crypto.hash(:sha256, redacted_json)
      |> Base.encode16(case: :lower)

    assert stored_hash == expected_hash

    # Kill and restart
    pid = Process.whereis(test_name)
    Process.exit(pid, :kill)
    Process.monitor(pid)

    receive do
      {:DOWN, _ref, :process, ^pid, _reason} -> :ok
    after
      1000 -> flunk("EventLog process did not terminate")
    end

    :timer.sleep(100)

    # Kill the Redactor before restarting
    redactor_pid = Process.whereis(redactor_name)

    if redactor_pid do
      Process.exit(redactor_pid, :kill)
      Process.monitor(redactor_pid)

      receive do
        {:DOWN, _ref, :process, ^redactor_pid, _reason} -> :ok
      after
        1000 -> flunk("Redactor process did not terminate")
      end
    end

    {:ok, _} = Redactor.start_link(name: redactor_name, test_mode: true)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    {:ok, [read_event]} = EventLog.read_stream(stream_id, test_name)

    # Verify payload is still redacted and hash matches
    assert Map.get(read_event.payload, "api_key") =~ ~r/\[REDACTED_/
    assert Map.get(read_event.payload, "normal") == "data"

    read_hash = read_event.payload_hash
    read_redacted_json = JSON.encode!(read_event.payload)

    expected_read_hash =
      :crypto.hash(:sha256, read_redacted_json)
      |> Base.encode16(case: :lower)

    assert read_hash == expected_read_hash
    assert read_hash == stored_hash
  end
end
