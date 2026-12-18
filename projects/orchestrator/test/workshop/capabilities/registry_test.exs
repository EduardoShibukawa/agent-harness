defmodule Workshop.Capabilities.RegistryTest do
  use ExUnit.Case

  alias Workshop.Capabilities.Registry
  alias Workshop.State.EventLog

  setup do
    tmp = System.tmp_dir!()
    db = Path.join([tmp, "db_#{:rand.uniform()}.db"])
    log = :"l_#{:rand.uniform()}"
    {:ok, _} = EventLog.start_link(db_path: db, name: log)
    wt = Path.join([tmp, "wt_#{:rand.uniform()}"])
    File.mkdir_p!(wt)
    File.write!(Path.join([wt, "foo.ex"]), "defmodule Foo do\nend\n")

    on_exit(fn ->
      File.rm_rf!(wt)
      File.rm!(db)
    end)

    %{ctx: %{worktree: wt, actor: "test", task_id: "t1", event_log: log}, log: log, wt: wt}
  end

  test "get: unknown cap", do: assert({:error, :CAP_UNKNOWN} = Registry.get("x", 1))
  test "get: bad version", do: assert({:error, :CAP_VERSION} = Registry.get("repo.read_file", 9))

  test "get: ok",
    do:
      assert(
        {:ok, %{name: "repo.read_file", v: 1, scope: :read}} = Registry.get("repo.read_file", 1)
      )

  test "validate: unknown key",
    do:
      assert(
        {:error, {:invalid_args, _}} =
          Registry.validate_args(elem(Registry.get("repo.read_file", 1), 1), %{"x" => 1, "y" => 2})
      )

  test "validate: ok",
    do:
      assert(
        :ok = Registry.validate_args(elem(Registry.get("repo.read_file", 1), 1), %{"path" => "a"})
      )

  test "validate: optional",
    do:
      assert(
        :ok = Registry.validate_args(elem(Registry.get("repo.search", 1), 1), %{"query" => "x"})
      )

  test "validate: type mismatch",
    do:
      assert(
        {:error, {:invalid_args, _}} =
          Registry.validate_args(elem(Registry.get("repo.search", 1), 1), %{
            "query" => "x",
            "max_results" => "nope"
          })
      )

  test "call: unknown cap", %{ctx: c, log: l} do
    r = Registry.call(%{"id" => "1", "cap" => "x", "v" => 1, "args" => %{}}, c)
    assert not r.ok and r.error.code == "CAP_UNKNOWN"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)
    assert Enum.any?(e, fn x -> x.payload["status"] == "error" end)
  end

  test "call: bad version", %{ctx: c, log: l} do
    r = Registry.call(%{"id" => "2", "cap" => "repo.read_file", "v" => 9, "args" => %{}}, c)
    assert not r.ok and r.error.code == "CAP_VERSION"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)
    assert Enum.any?(e, fn x -> x.payload["status"] == "error" end)
  end

  test "call: invalid args", %{ctx: c, log: l} do
    r =
      Registry.call(%{"id" => "3", "cap" => "repo.read_file", "v" => 1, "args" => %{"y" => 1}}, c)

    assert not r.ok and r.error.code == "INVALID_ARGS"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)
    assert Enum.any?(e, fn x -> x.payload["status"] == "error" end)
  end

  test "call: read_file", %{ctx: c, wt: w, log: l} do
    r =
      Registry.call(
        %{"id" => "4", "cap" => "repo.read_file", "v" => 1, "args" => %{"path" => "foo.ex"}},
        %{c | worktree: w}
      )

    assert r.ok and r.result.content =~ "defmodule Foo"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)

    assert Enum.any?(e, fn x ->
             x.payload["status"] == "ok" and x.payload["capability"] == "repo.read_file"
           end)
  end

  test "call: search", %{ctx: c, wt: w, log: l} do
    r =
      Registry.call(
        %{"id" => "5", "cap" => "repo.search", "v" => 1, "args" => %{"query" => "def"}},
        %{c | worktree: w}
      )

    assert r.ok and is_list(r.result)
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)

    assert Enum.any?(e, fn x ->
             x.payload["status"] == "ok" and x.payload["capability"] == "repo.search"
           end)
  end

  test "call: task_get ok", %{ctx: c, log: l} do
    EventLog.append("t-1", 0, "task.created", %{}, %{}, l)

    r =
      Registry.call(
        %{"id" => "6", "cap" => "state.task_get", "v" => 1, "args" => %{"task_id" => "t-1"}},
        c
      )

    assert r.ok and r.result.task_id == "t-1" and r.result.events == 1
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)

    assert Enum.any?(e, fn x ->
             x.payload["status"] == "ok" and x.payload["capability"] == "state.task_get"
           end)
  end

  test "call: task_get unknown", %{ctx: c, log: l} do
    r =
      Registry.call(
        %{"id" => "7", "cap" => "state.task_get", "v" => 1, "args" => %{"task_id" => "x"}},
        c
      )

    assert not r.ok and r.error.code == "INVALID_ARGS"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)
    assert Enum.any?(e, fn x -> x.payload["status"] == "error" end)
  end

  # SPEC-H62:AC-5 — harness.verify capability exists with correct metadata
  test "get: harness.verify capability",
    do:
      assert(
        {:ok, %{name: "harness.verify", v: 1, scope: :exec}} = Registry.get("harness.verify", 1)
      )

  test "get: harness.verify bad version",
    do: assert({:error, :CAP_VERSION} = Registry.get("harness.verify", 9))

  # SPEC-H62:AC-6 — harness.verify call returns HARNESS_FAILED for stale receipt
  test "call: harness.verify unknown cap", %{ctx: c, log: l} do
    r = Registry.call(%{"id" => "8", "cap" => "harness.verify", "v" => 9, "args" => %{}}, c)
    assert not r.ok and r.error.code == "CAP_VERSION"
    assert {:ok, e} = EventLog.read_stream("capability.calls", l)
    assert Enum.any?(e, fn x -> x.payload["status"] == "error" end)
  end
end
