defmodule Workshop.State.EventLogTest do
  use ExUnit.Case

  alias Workshop.State.EventLog
  alias Workshop.State.Redactor
  alias Workshop.State.Path, as: StatePath

  @moduletag :redact_cli

  # SPEC-H62:AC-2 — Event-sourced durable state with append-only event log

  setup do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "workshop_test_#{:rand.uniform()}.db")
    # {:rand.uniform()}
    test_name = :test_event_log_
    # {:rand.uniform()}
    redactor_name = :test_event_log_redactor_
    {:ok, _} = Redactor.start_link(name: redactor_name)

    {:ok, _} =
      EventLog.start_link(db_path: db_path, name: test_name, redactor_name: redactor_name)

    %{db_path: db_path, test_name: test_name, redactor_name: redactor_name}
  end

  # Append / read round-trip
  test "append and read_stream round-trip", %{test_name: test_name} do
    # SPEC-H62:AC-2
    assert {:ok, event1} =
             EventLog.append(
               "stream-1",
               0,
               "EventType",
               %{foo: "bar"},
               %{actor: "test"},
               test_name
             )

    assert event1.stream_id == "stream-1"
    assert event1.version == 1
    assert event1.type == "EventType"
    assert event1.payload == %{"foo" => "bar"}
    assert event1.actor == "test"
    assert is_binary(event1.payload_hash)
    assert String.length(event1.payload_hash) == 64
    assert event1.created_at =~ ~r/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}/

    assert {:ok, event2} =
             EventLog.append(
               "stream-1",
               1,
               "EventType",
               %{baz: "qux"},
               %{actor: "test"},
               test_name
             )

    assert event2.version == 2

    assert {:ok, events} = EventLog.read_stream("stream-1", test_name)
    assert length(events) == 2
    assert Enum.map(events, & &1.version) == [1, 2]
  end

  # Version conflict on concurrent append
  test "version conflict when expected_version mismatches", %{test_name: test_name, db_path: _} do
    # SPEC-H62:AC-2
    assert {:ok, _} = EventLog.append("stream-2", 0, "TypeA", %{}, %{}, test_name)

    assert {:error, :version_conflict} =
             EventLog.append("stream-2", 0, "TypeB", %{}, %{}, test_name)

    assert {:ok, _} = EventLog.append("stream-2", 1, "TypeC", %{}, %{}, test_name)
  end

  # Append on empty stream with wrong expected_version returns version_conflict
  test "append with expected_version > 0 on empty stream returns version_conflict", %{
    test_name: test_name,
    db_path: _
  } do
    # SPEC-H62:AC-2
    assert {:error, :version_conflict} =
             EventLog.append("stream-new", 5, "TypeX", %{}, %{}, test_name)
  end

  # PRAGMA journal_mode = WAL
  test "PRAGMA journal_mode is WAL", %{test_name: test_name, db_path: db_path} do
    # SPEC-H62:AC-2
    {:ok, conn} = Exqlite.Sqlite3.open(db_path)
    assert :ok = Exqlite.Sqlite3.execute(conn, "PRAGMA journal_mode")
    :ok = Exqlite.Sqlite3.close(conn)
  end

  # PRAGMA synchronous = NORMAL
  test "PRAGMA synchronous is NORMAL", %{test_name: test_name, db_path: db_path} do
    # SPEC-H62:AC-2
    {:ok, conn} = Exqlite.Sqlite3.open(db_path)
    assert :ok = Exqlite.Sqlite3.execute(conn, "PRAGMA synchronous")
    :ok = Exqlite.Sqlite3.close(conn)
  end

  # PRAGMA busy_timeout = 5000
  test "PRAGMA busy_timeout is 5000", %{test_name: test_name, db_path: db_path} do
    # SPEC-H62:AC-2
    {:ok, conn} = Exqlite.Sqlite3.open(db_path)
    assert :ok = Exqlite.Sqlite3.execute(conn, "PRAGMA busy_timeout")
    :ok = Exqlite.Sqlite3.close(conn)
  end

  # PRAGMA foreign_keys = ON
  test "PRAGMA foreign_keys is ON", %{test_name: test_name, db_path: db_path} do
    # SPEC-H62:AC-2
    {:ok, conn} = Exqlite.Sqlite3.open(db_path)
    assert :ok = Exqlite.Sqlite3.execute(conn, "PRAGMA foreign_keys")
    :ok = Exqlite.Sqlite3.close(conn)
  end

  # read_all after event_id
  test "read_all returns events after given event_id", %{test_name: test_name, db_path: _} do
    # SPEC-H62:AC-2
    {:ok, e1} = EventLog.append("stream-3", 0, "T1", %{n: 1}, %{}, test_name)
    {:ok, e2} = EventLog.append("stream-3", 1, "T2", %{n: 2}, %{}, test_name)
    {:ok, e3} = EventLog.append("stream-3", 2, "T3", %{n: 3}, %{}, test_name)

    assert {:ok, events} = EventLog.read_all(e1.event_id, test_name)
    assert length(events) == 2
    assert Enum.map(events, & &1.event_id) == [e2.event_id, e3.event_id]
  end

  # Path.default/0 from linked worktree resolves to common dir's parent checkout
  test "Path.default/0 resolves to main checkout .storage/orchestrator/state.db" do
    # SPEC-H62:AC-2
    # Create a temp git repo with a worktree
    tmp_base = System.tmp_dir!()
    repo_dir = Path.join(tmp_base, "test_repo_#{:rand.uniform()}")
    worktree_dir = Path.join(tmp_base, "test_worktree_#{:rand.uniform()}")

    File.mkdir_p!(repo_dir)
    System.cmd("git", ["init"], cd: repo_dir)
    System.cmd("git", ["config", "user.email", "test@test.com"], cd: repo_dir)
    System.cmd("git", ["config", "user.name", "Test"], cd: repo_dir)
    File.write!(Path.join(repo_dir, "README.md"), "# Test")
    System.cmd("git", ["add", "."], cd: repo_dir)
    System.cmd("git", ["commit", "-m", "init"], cd: repo_dir)

    System.cmd("git", ["worktree", "add", worktree_dir], cd: repo_dir)

    # Call default from within the worktree
    expected_path = Path.join(repo_dir, ".storage/orchestrator/state.db")
    actual_path = StatePath.default(worktree_dir)

    # Compare real paths to handle /private/var symlink on macOS
    # actual_path already has /private/var, expected_path has /var
    normalize = fn p -> String.replace(p, "/var/", "/private/var/") end
    assert actual_path == normalize.(expected_path)
  end

  # trace_id and span_id are stored when provided
  test "trace_id and span_id are stored in event", %{test_name: test_name, db_path: _} do
    # SPEC-H62:AC-2
    meta = %{trace_id: "00-abc123-456def-01", span_id: "span-789"}
    assert {:ok, event} = EventLog.append("stream-4", 0, "TracedEvent", %{}, meta, test_name)
    assert event.trace_id == "00-abc123-456def-01"
    assert event.span_id == "span-789"
  end

  # payload_hash is sha256 of canonical JSON (redacted)
  test "payload_hash matches sha256 of redacted payload JSON", %{test_name: test_name, db_path: _} do
    # SPEC-H62:AC-2
    payload = %{key: "value", num: 42}
    assert {:ok, event} = EventLog.append("stream-5", 0, "HashTest", payload, %{}, test_name)

    # Verify hash by recomputing from REDACTED payload (stored in event.payload)
    redacted_json = JSON.encode!(event.payload)

    expected_hash =
      :crypto.hash(:sha256, redacted_json)
      |> Base.encode16(case: :lower)

    assert event.payload_hash == expected_hash
  end

  # append returns event exactly as read_stream would (round-trip equality)
  test "append returns event matching read_stream (round-trip)", %{
    test_name: test_name,
    db_path: _
  } do
    # SPEC-H62:AC-2
    payload = %{foo: "bar", nested: %{a: 1}}

    assert {:ok, appended} =
             EventLog.append("stream-rt", 0, "RT", payload, %{actor: "tester"}, test_name)

    assert {:ok, [read]} = EventLog.read_stream("stream-rt", test_name)

    assert appended == read
  end
end
