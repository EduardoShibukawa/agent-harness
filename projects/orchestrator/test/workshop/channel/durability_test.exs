defmodule Workshop.Channel.DurabilityTest do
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

    base = [name: broker, event_log: log, redactor: redactor, token_dir: tok]
    opts = Keyword.merge(base ++ [executor: executor, tree_check: :skip], overrides)
    start_supervised!({Broker, opts})
    %{broker: broker, log: log, token_dir: tok, broker_opts: opts}
  end

  defp await_result!(log, msg_id, attempts \\ 100) do
    {:ok, events} = EventLog.read_all(0, log)

    cond do
      Enum.any?(events, &(&1.type == "channel.result" and &1.payload["msg_id"] == msg_id)) ->
        :ok

      attempts > 0 ->
        Process.sleep(20)
        await_result!(log, msg_id, attempts - 1)

      true ->
        flunk("no channel.result for #{msg_id}")
    end
  end

  defp token!(dir) do
    {:ok, token} = Token.mint(@claims, dir: dir)
    token
  end

  test "a replayed token is denied and logged" do
    # SPEC-H67:AC-5
    stack = stack(fn _job, _ctx -> {:ok, %{"verdict" => "PASS"}} end, [])
    token = token!(stack.token_dir)
    assert {:ok, _receipt} = Broker.submit(@request, token, name: stack.broker)
    assert {:error, :CHANNEL_TOKEN_REPLAYED} = Broker.submit(@request, token, name: stack.broker)
    {:ok, events} = EventLog.read_all(0, stack.log)

    assert Enum.any?(
             events,
             &(&1.type == "channel.denied" and &1.payload["reason"] == "CHANNEL_TOKEN_REPLAYED")
           )
  end

  test "an accepted request without a result completes exactly once across a restart" do
    # SPEC-H67:AC-8
    test_pid = self()
    msg_id = "0123456789ABCDEFGHJKMNPQRS"

    stack =
      stack(
        fn _job, _ctx ->
          send(test_pid, :executed)
          {:ok, %{"verdict" => "PASS", "tests_run" => 9}}
        end,
        []
      )

    {:ok, _event} =
      EventLog.append(
        "channel:" <> msg_id,
        0,
        "channel.accepted",
        %{"request" => @request, "msg_id" => msg_id},
        %{actor: "test"},
        stack.log
      )

    stop_supervised(Broker)
    start_supervised!({Broker, stack.broker_opts})
    assert_receive :executed, 2_000
    # :executed fires inside the job, before the broker appends channel.result.
    # Restarting in that gap is a mid-job kill, which replays the job again;
    # this test is about a restart after the result is durable.
    await_result!(stack.log, msg_id)
    stop_supervised(Broker)
    start_supervised!({Broker, stack.broker_opts})
    refute_receive :executed, 300

    {:ok, events} = EventLog.read_all(0, stack.log)

    assert Enum.count(
             events,
             &(&1.type == "channel.result" and &1.payload["msg_id"] == msg_id)
           ) == 1
  end
end
