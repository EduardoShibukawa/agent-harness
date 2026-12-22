defmodule Cavaco.SessionTest do
  use ExUnit.Case, async: true

  alias Cavaco.Session

  defp tmp_path do
    dir = Path.join(System.tmp_dir!(), "agent-session-test-#{System.unique_integer([:positive])}")

    on_exit(fn -> File.rm_rf(dir) end)
    Path.join(dir, "sessions.jsonl")
  end

  test "new/1 builds a session with defaults and no global state" do
    session = Session.new(cwd: "/repo/app", config: %{"model" => "m"})

    assert session.id =~ ~r/^[0-9a-f]{16}$/
    assert session.cwd == "/repo/app"
    assert session.config == %{"model" => "m"}
    assert session.trusted == false
    assert session.history == []
    assert session.usage == %{input_tokens: 0, output_tokens: 0}
    assert session.started_at
  end

  test "new/1 accepts an injected id for determinism" do
    assert Session.new(id: "sess-1").id == "sess-1"
  end

  test "record/2 and add_usage/3 are pure in-memory updates" do
    session = Session.new(id: "sess-1")

    updated =
      session
      |> Session.record(%{"role" => "user", "text" => "hi"})
      |> Session.record(%{"role" => "assistant", "text" => "hello"})
      |> Session.add_usage(10, 5)

    assert updated.history == [
             %{"role" => "user", "text" => "hi"},
             %{"role" => "assistant", "text" => "hello"}
           ]

    assert updated.usage == %{input_tokens: 10, output_tokens: 5}
    # Original is untouched.
    assert session.history == []
    assert session.usage == %{input_tokens: 0, output_tokens: 0}
  end

  # SPEC-H73:AC-1 — append-only JSONL records with IDs and resume by ID.
  test "append/2 writes one JSON line per snapshot" do
    path = tmp_path()

    :ok = Session.append(Session.new(id: "sess-1", cwd: "/repo"), path)
    :ok = Session.append(Session.new(id: "sess-2", cwd: "/other"), path)

    lines = path |> File.read!() |> String.split("\n", trim: true)
    assert length(lines) == 2

    assert {:ok, records} = Session.read(path)
    assert [%{"id" => "sess-1"}, %{"id" => "sess-2"}] = records
  end

  test "resume/2 rebuilds the session by id" do
    path = tmp_path()

    session =
      Session.new(id: "sess-1", cwd: "/repo", config: %{"model" => "m"}, trusted: true)
      |> Session.record(%{"role" => "user", "text" => "hi"})
      |> Session.add_usage(7, 3)

    :ok = Session.append(session, path)

    assert {:ok, resumed} = Session.resume("sess-1", path)
    assert resumed.id == "sess-1"
    assert resumed.cwd == "/repo"
    assert resumed.config == %{"model" => "m"}
    assert resumed.trusted == true
    assert resumed.history == [%{"role" => "user", "text" => "hi"}]
    assert resumed.usage == %{input_tokens: 7, output_tokens: 3}
  end

  test "resume/2 returns the latest snapshot for an id" do
    path = tmp_path()

    :ok = Session.append(Session.new(id: "sess-1", cwd: "/old"), path)
    :ok = Session.append(Session.new(id: "sess-2", cwd: "/other"), path)
    :ok = Session.append(Session.new(id: "sess-1", cwd: "/new"), path)

    assert {:ok, resumed} = Session.resume("sess-1", path)
    assert resumed.cwd == "/new"
  end

  test "resume/2 reports :not_found for unknown ids and missing files" do
    path = tmp_path()

    assert {:error, :not_found} = Session.resume("nope", path)
  end

  test "read/2 yields an empty list for a missing file" do
    assert {:ok, []} =
             Session.read(
               Path.join(
                 System.tmp_dir!(),
                 "agent-missing-#{System.unique_integer([:positive])}.jsonl"
               )
             )
  end
end
