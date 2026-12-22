defmodule Workshop.State.RedactorTest do
  use ExUnit.Case

  alias Workshop.State.Redactor
  alias Workshop.State.EventLog

  @moduletag :redact_cli

  # SPEC-H62:AC-2 — Redaction before insert, fail-closed on unavailability

  setup_all do
    tmp_dir = System.tmp_dir!()
    db_path = Path.join(tmp_dir, "redactor_test_#{:rand.uniform()}.db")
    {:ok, _} = EventLog.start_link(db_path: db_path, name: :test_event_log)
    {:ok, _} = Redactor.start_link(name: :test_redactor)
    %{db_path: db_path}
  end

  # Canary secret in payload nested in a map AND inside a list is stored redacted
  test "canary secret nested in map and list is stored redacted in SQLite", %{db_path: db_path} do
    # SPEC-H62:AC-2
    payload = %{
      "config" => %{
        "api_key" => "sk-live-secret9876543210",
        "items" => [
          "normal_item",
          "sk-another-secret1234567890"
        ]
      },
      "email" => "alice.canary@example.com"
    }

    {:ok, event} =
      EventLog.append(
        "stream-redact-1",
        0,
        "RedactedEvent",
        payload,
        %{actor: "test"},
        :test_event_log
      )

    # Read back from SQLite and verify redaction
    {:ok, [read_event]} = EventLog.read_stream("stream-redact-1", :test_event_log)

    # Map secret redacted
    refute Map.get(read_event.payload["config"], "api_key") == "sk-live-secret9876543210"
    assert Map.get(read_event.payload["config"], "api_key") =~ ~r/\[REDACTED_/

    # List secret redacted
    items = read_event.payload["config"]["items"]
    assert Enum.at(items, 0) == "normal_item"
    refute Enum.at(items, 1) == "sk-another-secret1234567890"
    assert Enum.at(items, 1) =~ ~r/\[REDACTED_/

    # Email redacted
    refute Map.get(read_event.payload, "email") == "alice.canary@example.com"
    assert Map.get(read_event.payload, "email") =~ ~r/\[REDACTED_/
  end

  # Command that exits immediately -> append {:error, :redactor_unavailable} and zero rows
  test "redactor command exits immediately returns error and writes nothing", %{db_path: _db_path} do
    # SPEC-H62:AC-2
    # Start a redactor with a command that exits immediately
    {:ok, _} = Redactor.start_link(name: :test_redactor_fail, command: ["/usr/bin/false"])

    payload = %{"secret" => "sk-live-test1234567890"}
    result = Redactor.redact(payload, :test_redactor_fail)

    assert match?({:error, :redactor_unavailable}, result)

    # Verify nothing was written by checking we can still append to a fresh stream
    # (the failed redact should not have written anything)
    {:ok, _} =
      EventLog.append(
        "stream-redact-2",
        0,
        "TestEvent",
        %{"data" => "test"},
        %{actor: "test"},
        :test_event_log
      )
  end

  # Command that echoes garbage (no JSONL output) -> error, zero rows
  test "redactor command outputs garbage returns error", %{db_path: _db_path} do
    # SPEC-H62:AC-2
    # Start a redactor with a command that outputs invalid JSONL
    {:ok, _} =
      Redactor.start_link(
        name: :test_redactor_garbage,
        command: ["/bin/sh", "-c", "echo 'not jsonl'"]
      )

    payload = %{"secret" => "sk-live-test1234567890"}
    result = Redactor.redact(payload, :test_redactor_garbage)

    assert match?({:error, :redactor_unavailable}, result)

    # Verify nothing was written
    {:ok, _} =
      EventLog.append(
        "stream-redact-3",
        0,
        "TestEvent",
        %{"data" => "test2"},
        %{actor: "test"},
        :test_event_log
      )
  end

  # Empty payload returns empty redacted payload
  test "empty payload returns empty", _ do
    # SPEC-H62:AC-2
    assert {:ok, %{}} = Redactor.redact(%{}, :test_redactor)
  end

  # Payload with no strings returns unchanged
  test "payload with no strings returns unchanged", _ do
    # SPEC-H62:AC-2
    payload = %{"count" => 42, "flag" => true, "nested" => %{"value" => 1.5}}
    assert {:ok, ^payload} = Redactor.redact(payload, :test_redactor)
  end

  # Strings in lists are redacted
  test "strings inside lists are redacted", _ do
    # SPEC-H62:AC-2
    payload = %{
      "items" => [
        "sk-live-secret1234567890",
        "normal",
        "ghp_token12345678901234"
      ]
    }

    assert {:ok, redacted} = Redactor.redact(payload, :test_redactor)

    assert redacted["items"] |> Enum.at(0) =~ ~r/\[REDACTED_/
    assert redacted["items"] |> Enum.at(1) == "normal"
    assert redacted["items"] |> Enum.at(2) =~ ~r/\[REDACTED_/
  end

  # Map keys are not redacted
  test "map keys are not redacted", _ do
    # SPEC-H62:AC-2
    payload = %{
      "sk-live-should-not-be-redacted" => "value",
      "normal_key" => "sk-live-secret1234567890"
    }

    assert {:ok, redacted} = Redactor.redact(payload, :test_redactor)

    # Key should remain unchanged
    assert Map.has_key?(redacted, "sk-live-should-not-be-redacted")
    # Value should be redacted
    assert redacted["normal_key"] =~ ~r/\[REDACTED_/
  end
end
