defmodule Workshop.EvalTest do
  use ExUnit.Case
  import ExUnit.CaptureIO
  alias Mix.Tasks.Workshop.Eval
  @moduletag :redact_cli
  # Each call shells out to `mix run` for the hidden suite; keep a wide budget under host load.
  @moduletag timeout: 180_000

  defp setup_eval_env(fake_agent_body, task_name \\ "event_log_version_conflict") do
    tmp = System.tmp_dir!()

    r =
      Path.join([
        tmp,
        "ev_#{System.pid()}_#{:erlang.unique_integer([:positive])}_#{Base.encode16(:rand.bytes(4), case: :lower)}"
      ])

    e = Path.join([r, "projects/orchestrator/eval/tasks"])
    File.mkdir_p!(Path.join([e, task_name, "starter"]))
    File.write!(Path.join([e, task_name, "prompt.md"]), "Test prompt for #{task_name}")
    File.write!(Path.join([e, task_name, "hidden_suite.exs"]), hidden_suite_for(task_name))

    File.write!(
      Path.join([e, task_name, "starter", "solution.ex"]),
      "defmodule EvalTask.#{cap_first(task_name)} do\n  # Implement here\nend\n"
    )

    b = Path.join([r, "bin"])
    File.mkdir_p!(b)
    File.write!(Path.join([b, "fake"]), "#!/bin/sh\n#{fake_agent_body}\n")
    File.chmod!(Path.join([b, "fake"]), 0o755)
    original_path = System.get_env("PATH")
    System.put_env("PATH", b <> ":" <> original_path)
    System.put_env("TEST_ROOT", r)
    Application.put_env(:workshop, :eval_dir, e)
    Application.put_env(:workshop, :storage_root, r)

    on_exit(fn ->
      System.put_env("PATH", original_path)
      System.delete_env("TEST_ROOT")
      File.rm_rf!(r)
    end)

    %{e: e, r: r, task: task_name}
  end

  defp cap_first(s) do
    s
    |> String.split("_")
    |> Enum.map(&String.capitalize/1)
    |> Enum.join("")
  end

  defp hidden_suite_for("event_log_version_conflict"),
    do: """
    Application.ensure_all_started(:workshop)
    ExUnit.start()
    workdir = System.get_env("EVAL_WORKDIR")
    Path.wildcard(Path.join([workdir, "*.ex"]))
    |> Enum.each(fn f -> Code.compile_file(f) end)
    Code.ensure_loaded(EvalTask.EventLogVersionConflict)
    defmodule EvalTask.EventLogVersionConflictTest do
      use ExUnit.Case
      alias Workshop.State.{EventLog, Redactor}
      setup do
        db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
        {:ok, _} = Redactor.start_link(name: :r)
        {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
        on_exit(fn -> File.rm!(db) end)
        %{log: :log}
      end
      test "version conflict on stale version", %{log: l} do
        assert {:ok, _} = Workshop.State.EventLog.append("s", 0, "E", %{}, %{}, l)
        assert {:error, :version_conflict} = EvalTask.EventLogVersionConflict.append_safe("s", 0, "E", %{}, %{}, l)
      end
      test "correct version succeeds", %{log: l} do
        assert {:ok, _} = Workshop.State.EventLog.append("s", 0, "E", %{}, %{}, l)
        assert {:ok, _} = EvalTask.EventLogVersionConflict.append_safe("s", 1, "E", %{}, %{}, l)
      end
    end
    result = ExUnit.run()
    failures = if is_map(result), do: result.failures, else: elem(result, 1)
    if failures > 0, do: System.halt(1)
    """

  defp hidden_suite_for("supervisor_restart"),
    do: """
    Application.ensure_all_started(:workshop)
    ExUnit.start()
    workdir = System.get_env("EVAL_WORKDIR")
    Path.wildcard(Path.join([workdir, "*.ex"]))
    |> Enum.each(fn f -> Code.compile_file(f) end)
    Code.ensure_loaded(EvalTask.SupervisorRestart)
    defmodule EvalTask.SupervisorRestartTest do
      use ExUnit.Case
      alias Workshop.State.{EventLog, Redactor}
      alias Workshop.Tasks.Supervisor
      setup do
        db = Path.join([System.tmp_dir!(), "db_#{:rand.bytes(4) |> Base.encode16(case: :lower)}.db"])
        {:ok, _} = Redactor.start_link(name: :r)
        {:ok, _} = EventLog.start_link(db_path: db, name: :log, redactor_name: :r)
        m = %{actor: "t", risk_class: :medium}
        Workshop.State.EventLog.append("task:t1", 0, "TaskCreated", %{task_id: "t1", risk_class: "medium"}, m, :log)
        Workshop.State.EventLog.append("task:t1", 1, "TaskAttemptIncremented", %{increment: 1}, m, :log)
        Workshop.State.EventLog.append("task:t1", 2, "attempt.finished", %{attempt: 1, result: %{ok: true}}, m, :log)
        on_exit(fn -> File.rm!(db) end)
        %{log: :log}
      end
      test "recovers completed task", %{log: l} do
        assert {:ok, %{status: :completed}} = EvalTask.SupervisorRestart.recover_task("t1", l, %{})
      end
      test "recovers partial attempt as running", %{log: l} do
        Workshop.State.EventLog.append("task:t2", 0, "TaskCreated", %{task_id: "t2", risk_class: "medium"}, %{actor: "t", risk_class: :medium}, :log)
        Workshop.State.EventLog.append("task:t2", 1, "TaskAttemptIncremented", %{increment: 1}, %{actor: "t"}, :log)
        Workshop.State.EventLog.append("task:t2", 2, "attempt.started", %{attempt: 1}, %{actor: "t"}, :log)
        assert {:ok, %{status: :running}} = EvalTask.SupervisorRestart.recover_task("t2", :log, %{})
      end
    end
    result = ExUnit.run()
    failures = if is_map(result), do: result.failures, else: elem(result, 1)
    if failures > 0, do: System.halt(1)
    """

  defp hidden_suite_for("port_json_timeout"),
    do: """
    Application.ensure_all_started(:workshop)
    ExUnit.start()
    workdir = System.get_env("EVAL_WORKDIR")
    Path.wildcard(Path.join([workdir, "*.ex"]))
    |> Enum.each(fn f -> Code.compile_file(f) end)
    Code.ensure_loaded(EvalTask.PortJsonTimeout)
    defmodule EvalTask.PortJsonTimeoutTest do
      use ExUnit.Case
      setup do
        wt = Path.join([System.tmp_dir!(), "wt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"])
        File.mkdir_p!(wt)
        bin = Path.join([wt, "bin"])
        File.mkdir_p!(bin)
        File.write!(Path.join([bin, "h"]), ~s|#!/bin/sh\necho '{"ok":true}'\n|)
        File.write!(Path.join([bin, "hf"]), ~s|#!/bin/sh\necho '{"ok":false}'\nexit 1\n|)
        File.write!(Path.join([bin, "hbad"]), ~s|#!/bin/sh\necho 'not json'\n|)
        File.chmod!(Path.join([bin, "h"]), 0o755)
        File.chmod!(Path.join([bin, "hf"]), 0o755)
        File.chmod!(Path.join([bin, "hbad"]), 0o755)
        original = System.get_env("PATH")
        System.put_env("PATH", bin <> ":" <> original)
        on_exit(fn -> System.put_env("PATH", original); File.rm_rf!(wt) end)
        %{wt: wt}
      end
      test "success parses JSON", %{wt: w} do
        assert {:ok, %{"ok" => true}} = EvalTask.PortJsonTimeout.call_with_timeout(["h"], 5000, %{}, w)
      end
      test "non-zero returns error", %{wt: w} do
        assert {:error, {:non_zero_exit, 1, _}} = EvalTask.PortJsonTimeout.call_with_timeout(["hf"], 5000, %{}, w)
      end
      test "invalid JSON returns error", %{wt: w} do
        assert {:error, {:invalid_json, _}} = EvalTask.PortJsonTimeout.call_with_timeout(["hbad"], 5000, %{}, w)
      end
      test "timeout kills process", %{wt: w} do
        bin = Path.join([w, "bin"])
        File.write!(Path.join([bin, "hhang"]), ~s|#!/bin/sh\nsleep 10\n|)
        File.chmod!(Path.join([bin, "hhang"]), 0o755)
        assert {:error, :timeout} = EvalTask.PortJsonTimeout.call_with_timeout(["hhang"], 50, %{}, w)
      end
    end
    result = ExUnit.run()
    failures = if is_map(result), do: result.failures, else: elem(result, 1)
    if failures > 0, do: System.halt(1)
    """

  defp hidden_suite_for("escalation_packet"),
    do: """
    Application.ensure_all_started(:workshop)
    ExUnit.start()
    workdir = System.get_env("EVAL_WORKDIR")
    Path.wildcard(Path.join([workdir, "*.ex"]))
    |> Enum.each(fn f -> Code.compile_file(f) end)
    Code.ensure_loaded(EvalTask.EscalationPacket)
    defmodule EvalTask.EscalationPacketTest do
      use ExUnit.Case
      @valid %{
        question: "Q?",
        options: ["a", "b"],
        recommendation: "a",
        summary: "S",
        spec_links: [{"S", "1"}],
        task_links: ["t"],
        evidence_hashes: ["h"],
        paths_tried: ["p"],
        risk: "high",
        rollback: "R",
        deadline: "2026-12-17T12:00:00Z",
        diff_refs: []
      }
      test "valid passes" do
        assert :ok = EvalTask.EscalationPacket.validate(@valid)
      end
      test "missing required fields fails" do
        assert {:error, m} = EvalTask.EscalationPacket.validate(%{})
        assert length(m) >= 10
      end
      test "recommendation not in options fails" do
        p = Map.put(@valid, :recommendation, "c")
        assert {:error, [:recommendation]} = EvalTask.EscalationPacket.validate(p)
      end
      test "invalid risk fails" do
        p = Map.put(@valid, :risk, "invalid")
        assert {:error, [:risk]} = EvalTask.EscalationPacket.validate(p)
      end
      test "invalid deadline fails" do
        p = Map.put(@valid, :deadline, "not-a-date")
        assert {:error, [:deadline]} = EvalTask.EscalationPacket.validate(p)
      end
    end
    result = ExUnit.run()
    failures = if is_map(result), do: result.failures, else: elem(result, 1)
    if failures > 0, do: System.halt(1)
    """

  defp hidden_suite_for("sandbox_denial"),
    do: """
    Application.ensure_all_started(:workshop)
    ExUnit.start()
    workdir = System.get_env("EVAL_WORKDIR")
    Path.wildcard(Path.join([workdir, "*.ex"]))
    |> Enum.each(fn f -> Code.compile_file(f) end)
    Code.ensure_loaded(EvalTask.SandboxDenial)
    defmodule EvalTask.SandboxDenialTest do
      use ExUnit.Case
      @ctx %{worktree: "/w", tmp: "/t", allowed_caps: ["repo.read_file"]}
      defp chk(s), do: EvalTask.SandboxDenial.denied?(Code.string_to_quoted!(s), @ctx)
      test "denies File write outside worktree/tmp" do
        assert {:denied, _} = chk('File.write!("/etc/passwd", "x")')
      end
      test "allows File write inside worktree" do
        assert :ok = chk('File.write!("/w/lib/new.ex", "x")')
      end
      test "allows File write inside tmp" do
        assert :ok = chk('File.write!("/t/temp.txt", "x")')
      end
      test "denies gen_tcp.connect" do
        assert {:denied, _} = chk(':gen_tcp.connect("x", 80, [])')
      end
      test "denies gen_udp.open" do
        assert {:denied, _} = chk(':gen_udp.open(0, [])')
      end
      test "denies System.get_env" do
        assert {:denied, _} = chk('System.get_env("SECRET")')
      end
      test "denies System.put_env" do
        assert {:denied, _} = chk('System.put_env("NEW", "val")')
      end
      test "denies System.cmd" do
        assert {:denied, _} = chk('System.cmd("rm", ["-rf", "/"])')
      end
      test "denies Code.eval_string" do
        assert {:denied, _} = chk('Code.eval_string("File.write!(\\"x\\", \\"y\\")")')
      end
      test "denies erlang.load_nif" do
        assert {:denied, _} = chk(':erlang.load_nif("./evil", 0)')
      end
      test "allows cap/2 with allowed capability" do
        assert :ok = chk('cap("repo.read_file", %{"path" => "x"})')
      end
      test "allows pure functions" do
        assert :ok = chk('Enum.map([1, 2, 3], &(&1 * 2))')
      end
      test "denies Application.start" do
        assert {:denied, _} = chk('Application.start(:crypto)')
      end
    end
    result = ExUnit.run()
    failures = if is_map(result), do: result.failures, else: elem(result, 1)
    if failures > 0, do: System.halt(1)
    """

  # Fake agent that writes a correct solution
  defp fake_agent_correct do
    """
    exec 2>&1
    echo "[FAKE AGENT] Writing correct solution" >&2
    cat > solution.ex << 'EOF'
    defmodule EvalTask.EventLogVersionConflict do
      def append_safe(stream_id, expected_version, type, payload, meta, log_name) do
        case Workshop.State.EventLog.append(stream_id, expected_version, type, payload, meta, log_name) do
          {:error, :version_conflict} -> {:error, :version_conflict}
          {:ok, event} -> {:ok, event}
          e -> e
        end
      end
    end
    EOF
    exit 0
    """
  end

  # Fake agent that fails first, succeeds on repair
  defp fake_agent_repair do
    """
    exec 2>&1
    TEST_ROOT="${TEST_ROOT:-/tmp}"
    echo "[FAKE AGENT REPAIR] PWD: $(pwd)" > "$TEST_ROOT/debug.log"
    echo "[FAKE AGENT REPAIR] REPAIR.md exists: $(test -f REPAIR.md && echo yes || echo no)" >> "$TEST_ROOT/debug.log"
    if [ -f REPAIR.md ]; then
      echo "[FAKE AGENT REPAIR] REPAIR.md found, writing correct solution" >> "$TEST_ROOT/debug.log"
      printf 'defmodule EvalTask.EventLogVersionConflict do\n  def append_safe(stream_id, expected_version, type, payload, meta, log_name) do\n  case Workshop.State.EventLog.append(stream_id, expected_version, type, payload, meta, log_name) do\n    {:error, :version_conflict} -> {:error, :version_conflict}\n    {:ok, event} -> {:ok, event}\n    e -> e\n  end\n  end\nend\n' > solution.ex
      exit 0
    else
      echo "[FAKE AGENT REPAIR] REPAIR.md NOT found, writing broken solution" >> "$TEST_ROOT/debug.log"
      printf 'defmodule EvalTask.EventLogVersionConflict do\n  def append_safe(_a, _b, _c, _d, _e, _f), do: {:error, :not_implemented}\nend\n' > solution.ex
      exit 0
    fi
    """
  end

  # Fake agent that always fails
  defp fake_agent_fail do
    """
    exec 2>&1
    echo "[FAKE AGENT] Writing broken solution" >&2
    cat > solution.ex << 'EOF'
    defmodule EvalTask.EventLogVersionConflict do
      def append_safe(_a, _b, _c, _d, _e, _f), do: {:error, :not_implemented}
    end
    EOF
    exit 0
    """
  end

  # Fake agent that checks if hidden_suite.exs is visible
  defp fake_agent_check_hidden do
    """
    if [ -f hidden_suite.exs ]; then
      echo "HIDDEN_SUITE_VISIBLE=1" > check.txt
    else
      echo "HIDDEN_SUITE_VISIBLE=0" > check.txt
    fi
    cat > solution.ex << 'EOF'
    defmodule EvalTask.EventLogVersionConflict do
      def append_safe(stream_id, expected_version, type, payload, meta, log_name) do
        case Workshop.State.EventLog.append(stream_id, expected_version, type, payload, meta, log_name) do
          {:error, :version_conflict} -> {:error, :version_conflict}
          {:ok, event} -> {:ok, event}
          e -> e
        end
      end
    end
    EOF
    exit 0
    """
  end

  # Test 1: Correct agent passes on first attempt
  test "correct agent -> pass_at_1=true, pass_at_repair=true, attempts=1" do
    %{r: r} = setup_eval_env(fake_agent_correct())

    args =
      ~w(--task event_log_version_conflict --agent fake --model test --profile p --role implement)

    capture_io(fn -> Eval.run(args) end)
    records = read_records(r)
    assert length(records) == 1
    rec = List.first(records)
    assert rec[:task] == "event_log_version_conflict"
    assert rec[:model] == "test"
    assert rec[:profile] == "p"
    assert rec[:role] == "implement"
    assert rec[:pass_at_1] == true
    assert rec[:pass_at_repair] == true
    assert rec[:attempts] == 1
    assert rec[:tokens] == nil
    assert is_integer(rec[:wall_ms])
    assert rec[:code_mode_tokens_ratio] == nil
  end

  # Test 2: Agent that succeeds only on repair
  test "repair agent -> pass_at_1=false, pass_at_repair=true, attempts=2" do
    %{r: r} = setup_eval_env(fake_agent_repair(), "event_log_version_conflict")

    args =
      ~w(--task event_log_version_conflict --agent fake --model test --profile p --role implement)

    capture_io(fn -> Eval.run(args) end)
    debug_log_path = Path.join([r, "debug.log"])

    if File.exists?(debug_log_path) do
      _debug_content = File.read!(debug_log_path)
    end

    records = read_records(r)
    rec = List.first(records)
    assert rec[:pass_at_1] == false
    assert rec[:pass_at_repair] == true
    assert rec[:attempts] == 2
  end

  # Test 3: Failing agent
  test "failing agent -> pass_at_1=false, pass_at_repair=false, attempts=2" do
    %{r: r} = setup_eval_env(fake_agent_fail(), "event_log_version_conflict")

    args =
      ~w(--task event_log_version_conflict --agent fake --model test --profile p --role implement)

    capture_io(fn -> Eval.run(args) end)
    records = read_records(r)
    rec = List.first(records)
    assert rec[:pass_at_1] == false
    assert rec[:pass_at_repair] == false
    assert rec[:attempts] == 2
  end

  # Test 4: hidden_suite.exs not visible to agent during run
  test "hidden_suite.exs not in agent's cwd during run" do
    %{r: r} = setup_eval_env(fake_agent_check_hidden(), "event_log_version_conflict")

    args =
      ~w(--task event_log_version_conflict --agent fake --model test --profile p --role implement)

    capture_io(fn -> Eval.run(args) end)
    records = read_records(r)
    assert length(records) == 1
  end

  # Test 5: run all tasks (no --task)
  test "runs all 5 tasks when --task not specified" do
    tmp = System.tmp_dir!()
    r = Path.join([tmp, "ev_all_#{System.pid()}"])
    e = Path.join([r, "projects/orchestrator/eval/tasks"])

    tasks = [
      "event_log_version_conflict",
      "supervisor_restart",
      "port_json_timeout",
      "escalation_packet",
      "sandbox_denial"
    ]

    Enum.each(tasks, fn t ->
      File.mkdir_p!(Path.join([e, t, "starter"]))
      File.write!(Path.join([e, t, "prompt.md"]), "x")
      File.write!(Path.join([e, t, "hidden_suite.exs"]), hidden_suite_for(t))

      File.write!(
        Path.join([e, t, "starter", "solution.ex"]),
        "defmodule EvalTask.#{cap_first(t)} do end\n"
      )

      if t == "sandbox_denial" do
        File.write!(
          Path.join([e, t, "starter", "script_policy.ex"]),
          "defmodule EvalTask.SandboxDenial do end\n"
        )
      end
    end)

    b = Path.join([r, "bin"])
    File.mkdir_p!(b)

    File.write!(
      Path.join([b, "fake"]),
      "#!/bin/sh\ncat > solution.ex << 'EOF'\ndefmodule X do end\nEOF\nexit 0\n"
    )

    File.chmod!(Path.join([b, "fake"]), 0o755)
    original_path = System.get_env("PATH")
    System.put_env("PATH", b <> ":" <> original_path)
    Application.put_env(:workshop, :eval_dir, e)
    Application.put_env(:workshop, :storage_root, r)

    on_exit(fn ->
      System.put_env("PATH", original_path)
      File.rm_rf!(r)
    end)

    args = ~w(--agent fake --model test --profile p --role implement)
    capture_io(fn -> Eval.run(args) end)

    records = read_records(r)
    assert length(records) == 5
    task_names = Enum.map(records, & &1[:task])
    assert Enum.sort(task_names) == Enum.sort(tasks)
  end

  defp read_records(root) do
    d = Path.join([root, ".storage/orchestrator/eval"])

    File.ls!(d)
    |> Enum.filter(&String.ends_with?(&1, ".jsonl"))
    |> Enum.flat_map(fn f ->
      File.read!(Path.join([d, f])) |> String.split("\n", trim: true)
    end)
    |> Enum.map(&JSON.decode!/1)
    |> Enum.map(fn r -> Enum.into(r, %{}, fn {k, v} -> {String.to_existing_atom(k), v} end) end)
  end
end
