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

  # SPEC-H62:AC-5 — no orphan process after timeout
  @tag :sandbox
  test "run_script: timeout leaves no orphan process", %{ctx: c} do
    # CPU-bound script that runs long enough to be killed
    # String.duplicate + multiple String.reverse creates CPU work without anonymous functions
    source =
      "String.duplicate(\"ab\", 50_000_000) |> String.reverse() |> String.reverse() |> String.reverse()"

    # Capture the runner PID via on_spawn callback
    runner_pid_ref = self()

    result =
      Host.run_script(source, c,
        timeout_ms: 1_000,
        on_spawn: fn pid -> send(runner_pid_ref, {:runner_pid, pid}) end
      )

    assert {:error, "runner timed out"} = result

    # Wait for the on_spawn message
    assert_receive {:runner_pid, pid}, 1_000

    # Wait a bit after timeout for process cleanup
    Process.sleep(500)

    # Verify process is gone using kill -0 (checks if process exists without signaling)
    {_, status} = System.cmd("kill", ["-0", to_string(pid)], stderr_to_stdout: true)
    assert status != 0, "Expected process #{pid} to be dead, but it still exists"
  end

  # SPEC-H62:AC-5 — runner is its own process group leader (pgid == pid)
  @tag :sandbox
  @tag :ps_check
  test "run_script: runner is its own process group leader", %{ctx: c} do
    # Check if ps is available in the environment
    {_, ps_status} =
      System.cmd("ps", ["-o", "pgid=", "-p", to_string(System.pid())], stderr_to_stdout: true)

    if ps_status != 0 do
      IO.puts(
        "ps command unavailable in test environment (Operation not permitted), skipping process group leadership verification"
      )
    else
      source = "cap(\"repo.read_file\", %{\"path\" => \"foo.ex\"})"

      runner_pid_ref = self()

      result =
        Host.run_script(source, c,
          on_spawn: fn pid -> send(runner_pid_ref, {:runner_pid, pid}) end
        )

      assert {:ok, _} = result

      # Wait for the on_spawn message
      assert_receive {:runner_pid, pid}, 1_000

      # Query runner's PGID via ps
      {pgid_output, pgid_status} =
        System.cmd("ps", ["-o", "pgid=", "-p", to_string(pid)], stderr_to_stdout: true)

      assert pgid_status == 0, "ps failed to get runner PGID"
      runner_pgid = String.trim(pgid_output) |> String.to_integer()

      # Query test BEAM's own PGID
      test_beam_pid = System.pid()

      {test_pgid_output, test_pgid_status} =
        System.cmd("ps", ["-o", "pgid=", "-p", to_string(test_beam_pid)], stderr_to_stdout: true)

      assert test_pgid_status == 0, "ps failed to get test BEAM PGID"
      test_beam_pgid = String.trim(test_pgid_output) |> String.to_integer()

      # Runner must be its own group leader: pgid == pid
      assert runner_pgid == pid,
             "Runner PGID (#{runner_pgid}) must equal its PID (#{pid}) to be group leader"

      # Runner's group must be different from test BEAM's group
      assert runner_pgid != test_beam_pgid,
             "Runner PGID (#{runner_pgid}) must differ from test BEAM PGID (#{test_beam_pgid})"

      IO.puts(
        "Runner PID: #{pid}, Runner PGID: #{runner_pgid}, Test BEAM PGID: #{test_beam_pgid}"
      )

      # Also verify no orphan after this quick test
      Process.sleep(100)
      {_, status} = System.cmd("kill", ["-0", to_string(pid)], stderr_to_stdout: true)
      assert status != 0, "Runner process #{pid} should have exited after script completion"
    end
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
