defmodule Workshop.Harness.FastCheckTest do
  use ExUnit.Case

  alias Workshop.Harness.FastCheck
  alias Workshop.State.EventLog

  setup do
    tmp = System.tmp_dir!()
    db = Path.join([tmp, "db_#{:rand.uniform()}.db"])
    log = :"l_#{:rand.uniform()}"
    {:ok, _} = EventLog.start_link(db_path: db, name: log)
    wt = Path.join([tmp, "wt_#{:rand.uniform()}"])
    File.mkdir_p!(wt)
    File.mkdir_p!(Path.join([wt, "lib"]))
    File.mkdir_p!(Path.join([wt, "test"]))

    on_exit(fn ->
      File.rm_rf!(wt)
      File.rm!(db)
    end)

    ctx = %{worktree: wt, actor: "test", task_id: "t1", event_log: log}
    %{log: log, wt: wt, ctx: ctx}
  end

  # SPEC-H62:AC-6 — unknown file type returns empty diagnostics
  test "run: unknown type returns empty", %{ctx: c} do
    File.write!(Path.join([c.worktree, "README.md"]), "# Hello\n")
    result = FastCheck.run(["README.md"], %{c | task_id: "t-1"})
    assert result.evidence == false
    assert result.diagnostics == []
    assert result.tiers_run == []
  end

  # SPEC-H62:AC-6 — missing task_id returns error
  test "run: missing task_id returns error", %{ctx: c} do
    result = FastCheck.run(["README.md"], Map.delete(c, :task_id))
    assert result == {:error, {:invalid_args, "task_id is required"}}
  end

  # SPEC-H62:AC-6 — clean Elixir edit set passes with evidence: false
  test "run: clean elixir passes", %{ctx: c} do
    File.write!(
      Path.join([c.worktree, "lib", "foo.ex"]),
      "defmodule Foo do\n  def hello, do: :world\nend\n"
    )

    File.write!(
      Path.join([c.worktree, "test", "foo_test.exs"]),
      "defmodule FooTest do\n  use ExUnit.Case\n  test \"hello\" do assert Foo.hello() == :world end\nend\n"
    )

    File.write!(
      Path.join([c.worktree, "test", "test_helper.exs"]),
      "ExUnit.start()\n"
    )

    File.write!(
      Path.join([c.worktree, "mix.exs"]),
      "defmodule Workshop.MixProject do\n  use Mix.Project\n  def project do [app: :workshop, version: \"0.1.0\", elixir: \"~> 1.20\"] end\n  def application, do: [extra_applications: [:logger]]\nend\n"
    )

    System.cmd("mix", ["deps.get"], cd: c.worktree, stderr_to_stdout: true)

    result = FastCheck.run(["lib/foo.ex"], %{c | task_id: "t-2"})
    assert result.evidence == false
    assert result.diagnostics == []
    assert :elixir in result.tiers_run

    # Events recorded on task_id stream with event type as type field
    assert {:ok, events} = EventLog.read_stream("t-2", c.event_log)
    edit_events = Enum.filter(events, fn e -> e.type == "edit.applied" end)
    signal_events = Enum.filter(events, fn e -> e.type == "signal.emitted" end)

    assert Enum.any?(edit_events, fn e ->
             e.payload["task_id"] == "t-2" and e.payload["files"] == ["lib/foo.ex"]
           end)

    assert Enum.any?(signal_events, fn e ->
             e.payload["task_id"] == "t-2" and e.payload["status"] == "ok"
           end)
  end

  # SPEC-H62:AC-6 — Elixir compile error yields file:line diagnostic
  test "run: elixir error yields diagnostic", %{ctx: c} do
    File.write!(
      Path.join([c.worktree, "lib", "bad.ex"]),
      "defmodule Bad do\n  def boom do this_does_not_exist() end\nend\n"
    )

    File.write!(
      Path.join([c.worktree, "mix.exs"]),
      "defmodule Workshop.MixProject do\n  use Mix.Project\n  def project do [app: :workshop, version: \"0.1.0\", elixir: \"~> 1.20\"] end\n  def application, do: [extra_applications: [:logger]]\nend\n"
    )

    System.cmd("mix", ["deps.get"], cd: c.worktree, stderr_to_stdout: true)

    result = FastCheck.run(["lib/bad.ex"], %{c | task_id: "t-3"})
    assert result.evidence == false
    assert length(result.diagnostics) > 0
    diag = Enum.at(result.diagnostics, 0)
    assert diag.file =~ "bad.ex"
    assert diag.line > 0
    # First failing tier stops (only elixir ran)
    assert result.tiers_run == [:elixir]

    # signal.emitted with error status on task_id stream
    assert {:ok, events} = EventLog.read_stream("t-3", c.event_log)
    signal_events = Enum.filter(events, fn e -> e.type == "signal.emitted" end)

    assert Enum.any?(signal_events, fn e ->
             e.payload["task_id"] == "t-3" and e.payload["status"] == "error"
           end)
  end

  # SPEC-H62:AC-6 — registry capability metadata
  test "registry: harness.fast_check exists" do
    assert {:ok, %{name: "harness.fast_check", v: 1, scope: :exec}} =
             Workshop.Capabilities.Registry.get("harness.fast_check", 1)
  end

  # SPEC-H62:AC-6 — registry returns INVALID_ARGS when task_id missing
  test "registry: fast_check returns INVALID_ARGS for missing task_id" do
    tmp = System.tmp_dir!()
    db = Path.join([tmp, "db_#{:rand.uniform()}.db"])
    log = :"l_#{:rand.uniform()}"
    {:ok, _} = EventLog.start_link(db_path: db, name: log)
    on_exit(fn -> File.rm!(db) end)

    ctx = %{worktree: ".", actor: "test", event_log: log}

    request = %{
      "id" => "1",
      "cap" => "harness.fast_check",
      "v" => 1,
      "args" => %{"files" => ["lib/foo.ex"]}
    }

    response = Workshop.Capabilities.Registry.call(request, ctx)
    assert response[:ok] == false
    assert response[:error][:code] == "INVALID_ARGS"
    assert response[:error][:message] == "task_id is required"
  end
end
