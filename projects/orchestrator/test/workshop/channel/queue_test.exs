defmodule Workshop.Channel.QueueTest do
  use ExUnit.Case, async: true
  alias Workshop.Channel.{Broker, Token}
  alias Workshop.State.{EventLog, Redactor}

  @request %{
    "kind" => "sandbox.denial_suite",
    "task_id" => "T04",
    "commit" => "abc1234",
    "role" => "implementer"
  }

  @claims %{
    task_id: "T04",
    role: "implementer",
    dispatch_id: "d1",
    job_kinds: ["sandbox.denial_suite"]
  }

  defp stack(executor, overrides) do
    id = System.unique_integer([:positive])
    dir = Path.join(System.tmp_dir!(), "h67_t04_" <> Base.encode16(:crypto.strong_rand_bytes(8)))
    on_exit(fn -> File.rm_rf!(dir) end)
    broker = :"h67_broker_#{id}"
    log = :"h67_log_#{id}"
    redactor = :"h67_red_#{id}"
    tok = Path.join(dir, "tok")
    start_supervised!({Redactor, name: redactor})

    start_supervised!(
      {EventLog, db_path: Path.join(dir, "s.db"), name: log, redactor_name: redactor}
    )

    base = [
      name: broker,
      event_log: log,
      redactor: redactor,
      token_dir: tok,
      executor: executor,
      tree_check: :skip
    ]

    opts = Keyword.merge(base, overrides)
    start_supervised!({Broker, opts})
    %{broker: broker, log: log, token_dir: tok, broker_opts: opts}
  end

  defp token!(dir) do
    {:ok, token} = Token.mint(@claims, dir: dir)
    token
  end

  test "unknown kind or a command field is denied and never executed" do
    # SPEC-H67:AC-1
    test_pid = self()

    stack =
      stack(
        fn _job, _ctx ->
          send(test_pid, :executed)
          {:ok, %{}}
        end,
        []
      )

    for overrides <- [%{"kind" => "code_mode.run"}, %{"argv" => ["rm", "-rf"]}] do
      assert {:error, :CHANNEL_JOB_DENIED} =
               Broker.submit(
                 Map.merge(@request, overrides),
                 token!(stack.token_dir),
                 name: stack.broker
               )
    end

    Process.sleep(50)
    refute_received :executed
    {:ok, events} = EventLog.read_all(0, stack.log)
    assert Enum.count(events, &(&1.type == "channel.denied")) == 2
  end

  test "the sixth open job is denied with CHANNEL_FULL and a denial event" do
    # SPEC-H67:AC-9
    stack =
      stack(
        fn _job, _ctx ->
          Process.sleep(400)
          {:ok, %{"verdict" => "PASS"}}
        end,
        []
      )

    tokens = for _ <- 1..5, do: token!(stack.token_dir)

    tasks =
      Enum.map(tokens, fn token ->
        Task.async(fn -> Broker.submit(@request, token, name: stack.broker) end)
      end)

    Process.sleep(150)

    assert {:error, :CHANNEL_FULL} =
             Broker.submit(@request, token!(stack.token_dir), name: stack.broker)

    {:ok, events} = EventLog.read_all(0, stack.log)

    assert Enum.any?(
             events,
             &(&1.type == "channel.denied" and &1.payload["reason"] == "CHANNEL_FULL")
           )

    Enum.each(tasks, &Task.await(&1, 5_000))
  end

  test "the default tree check denies a request with no pinned repo" do
    # SPEC-H67:AC-2
    stack = stack(fn _job, _ctx -> {:ok, %{}} end, [])
    stop_supervised(Broker)
    start_supervised!({Broker, Keyword.delete(stack.broker_opts, :tree_check)})

    assert {:error, :CHANNEL_UNTRUSTED_TREE} =
             Broker.submit(@request, token!(stack.token_dir), name: stack.broker)

    {:ok, events} = EventLog.read_all(0, stack.log)
    assert Enum.any?(events, &(&1.type == "channel.denied"))
  end
end
