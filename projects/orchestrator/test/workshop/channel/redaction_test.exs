defmodule Workshop.Channel.RedactionTest do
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

  test "a canary in the request is redacted before it is persisted or returned" do
    # SPEC-H67:AC-7
    canary = Enum.join(["sk", "live", "canary", "0123456789"], "-")
    stack = stack(fn _job, _ctx -> {:ok, %{"verdict" => "PASS"}} end, [])

    assert {:ok, receipt} =
             Broker.submit(
               Map.put(@request, "idempotency_key", canary),
               token!(stack.token_dir),
               name: stack.broker
             )

    {:ok, events} = EventLog.read_all(0, stack.log)
    refute inspect(events) =~ canary
    refute inspect(receipt) =~ canary

    assert Enum.any?(
             events,
             &(&1.type == "channel.accepted" and inspect(&1.payload) =~ "[REDACTED")
           )
  end

  test "a redactor failure rejects the request and persists nothing" do
    # SPEC-H67:AC-6
    missing = :"h67_missing_redactor_#{System.unique_integer([:positive])}"
    stack = stack(fn _job, _ctx -> {:ok, %{}} end, redactor: missing)

    assert {:error, :CHANNEL_REDACT_FAILED} =
             Broker.submit(@request, token!(stack.token_dir), name: stack.broker)

    assert {:ok, []} = EventLog.read_all(0, stack.log)
  end
end
