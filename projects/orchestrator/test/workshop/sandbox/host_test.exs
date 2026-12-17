defmodule Workshop.Sandbox.HostTest do
  use ExUnit.Case

  alias Workshop.Sandbox.Host
  alias Workshop.State.EventLog

  @tag :sandbox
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

    ctx = %{
      worktree: wt,
      actor: "test",
      task_id: "t1",
      event_log: log,
      traceparent: nil,
      tracestate: nil
    }

    %{ctx: ctx, log: log, wt: wt}
  end

  # SPEC-H62:AC-5 — valid script reading a file via cap returns content
  @tag :sandbox
  test "run_script: valid repo.read_file cap returns content", %{ctx: c} do
    source = "cap(\"repo.read_file\", %{\"path\" => \"foo.ex\"})"
    assert {:ok, result} = Host.run_script(source, c)
    assert is_map(result)
    assert result["content"] =~ "defmodule Foo"
  end

  # SPEC-H62:AC-5 — script using File.read! rejected before launch
  @tag :sandbox
  test "run_script: File.read! rejected by ScriptPolicy", %{ctx: c} do
    source = "File.read!(\"foo.ex\")"

    assert {:error, "script validation failed: module 'File' is not allowed"} =
             Host.run_script(source, c)
  end

  # SPEC-H62:AC-5 — script using System.cmd rejected before launch
  @tag :sandbox
  test "run_script: System.cmd rejected by ScriptPolicy", %{ctx: c} do
    source = "System.cmd(\"ls\", [\"-la\"])"

    assert {:error, "script validation failed: module 'System' is not allowed"} =
             Host.run_script(source, c)
  end

  # SPEC-H62:AC-5 — looping script killed at timeout with no orphan
  @tag :sandbox
  test "run_script: timeout kills runner", %{ctx: c} do
    # Use a valid script that does a large computation without anonymous functions
    # List.duplicate/2 + Enum.join/2 creates a large string without anonymous functions
    source = "List.duplicate(\"x\", 5000000) |> Enum.join(\"\")"
    # Use very short timeout for test
    assert {:error, "runner timed out"} = Host.run_script(source, c, timeout_ms: 50)
  end

  # SPEC-H62:AC-5 — write capability denied at request time
  @tag :sandbox
  test "run_script: write capability scope denied", %{ctx: c} do
    # harness.verify has scope :exec, should be denied
    source = "cap(\"harness.verify\", %{})"
    assert {:ok, result} = Host.run_script(source, c)
    # The runner gets an error response from host, which causes runner to exit with error
    assert match?({:error, _}, result) or (is_map(result) and result["error"])
  end

  # SPEC-H62:AC-5 — unknown capability denied
  @tag :sandbox
  test "run_script: unknown capability denied", %{ctx: c} do
    source = "cap(\"unknown.cap\", %{})"
    assert {:ok, result} = Host.run_script(source, c)
    assert match?({:error, _}, result) or (is_map(result) and result["error"])
  end

  # SPEC-H62:AC-5 — invalid args rejected
  @tag :sandbox
  test "run_script: invalid args rejected", %{ctx: c} do
    source = "cap(\"repo.read_file\", %{\"unknown\" => \"foo\"})"
    assert {:ok, result} = Host.run_script(source, c)
    assert match?({:error, _}, result) or (is_map(result) and result["error"])
  end

  # SPEC-H62:AC-5 — ScriptPolicy.validate called before launch
  @tag :sandbox
  test "run_script: validation happens before spawn", %{ctx: c} do
    source = "Code.eval_string(\"1 + 1\")"
    # Should fail fast without spawning runner
    assert {:error, "script validation failed: module 'Code' is not allowed"} =
             Host.run_script(source, %{c | worktree: "/nonexistent"})
  end

  # SPEC-H62:AC-5 — multiple cap calls in sequence (last expression wins)
  @tag :sandbox
  test "run_script: multiple cap calls", %{ctx: c, wt: w} do
    File.write!(Path.join([w, "bar.ex"]), "defmodule Bar do\nend\n")

    source = """
    cap("repo.read_file", %{"path" => "foo.ex"})
    cap("repo.read_file", %{"path" => "bar.ex"})
    """

    assert {:ok, result} = Host.run_script(source, c)
    assert is_map(result)
    # Last expression (second cap call) returns bar.ex content
    assert result["content"] =~ "defmodule Bar"
    assert result["path"] =~ "bar.ex"
  end
end
