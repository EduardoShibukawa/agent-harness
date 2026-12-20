defmodule Workshop.Channel.LauncherTest do
  use ExUnit.Case, async: true

  alias Mix.Tasks.Workshop.Channel, as: ChannelTask
  alias Workshop.Channel.{DenialSuite, Token}
  alias Workshop.State.{EventLog, Redactor}

  @kind "sandbox.denial_suite"
  @request %{"kind" => @kind, "task_id" => "T06", "commit" => "abc1234", "role" => "implementer"}
  @claims %{task_id: "T06", role: "implementer", dispatch_id: "d1", job_kinds: [@kind]}

  setup do
    dir = Path.join(System.tmp_dir!(), "h67_t06_" <> Base.encode16(:crypto.strong_rand_bytes(8)))
    File.mkdir_p!(dir)
    on_exit(fn -> File.rm_rf!(dir) end)
    %{dir: dir}
  end

  # SPEC-H67:AC-10
  test "the launchd plist has the required keys and no secrets", _context do
    body = File.read!("priv/channel/com.hkit.channel.plist")
    assert String.starts_with?(body, "<?xml") and String.ends_with?(String.trim(body), "</plist>")

    keys = ~w(Label com.hkit.channel ProgramArguments RunAtLoad KeepAlive StandardOutPath
              StandardErrorPath EnvironmentVariables workshop.channel serve)
    Enum.each(keys, &assert(body =~ &1))

    refute body =~ "sk-live"
    refute body =~ ~r/\b[0-9a-f]{64}\b/
  end

  # SPEC-H67:AC-10
  test "the UDS accepts a token and denies replays", %{dir: dir} do
    server = serve!(dir)
    {:ok, token} = Token.mint(@claims, dir: server.token_dir)

    assert %{"verdict" => "PASS"} =
             ask(server.socket_path, %{"token" => token, "request" => @request})

    assert Bitwise.band(File.stat!(server.socket_path).mode, 0o777) == 0o600

    assert %{"error" => "CHANNEL_TOKEN_INVALID"} =
             ask(server.socket_path, %{"token" => "not-a-token", "request" => @request})

    assert %{"error" => "CHANNEL_TOKEN_REPLAYED"} =
             ask(server.socket_path, %{"token" => token, "request" => @request})

    {:ok, events} = EventLog.read_all(0, server.log)
    assert Enum.any?(events, &(&1.type == "channel.result"))
  end

  # SPEC-H67:AC-10
  test "the denial-suite receipt is PASS or FAIL", %{dir: dir} do
    failing = script!(dir, "failing_mix", "exit 1")

    assert {:ok, %{"verdict" => "FAIL", "tests_run" => 0, "seatbelt_branch" => 0}} =
             DenialSuite.run(%{}, %{pinned_repo: dir, mix_bin: failing, timeout_ms: 5_000})

    slow = script!(dir, "slow_mix", "sleep 10")

    assert {:ok, %{"verdict" => "FAIL"}} =
             DenialSuite.run(%{}, %{pinned_repo: dir, mix_bin: slow, timeout_ms: 300})

    passing =
      script!(dir, "passing_mix", "yes branch=seatbelt | head -9; echo '9 tests, 0 failures'")

    assert {:ok, %{"verdict" => "PASS", "tests_run" => 9, "seatbelt_branch" => 9}} =
             DenialSuite.run(%{}, %{pinned_repo: dir, mix_bin: passing, timeout_ms: 5_000})
  end

  defp serve!(dir) do
    log = :"t06_log_#{System.unique_integer([:positive])}"
    redactor = :"t06_red_#{System.unique_integer([:positive])}"
    token_dir = Path.join(dir, "tokens")
    start_supervised!({Redactor, name: redactor})

    start_supervised!(
      {EventLog, db_path: Path.join(dir, "state.db"), name: log, redactor_name: redactor}
    )

    broker_opts = [
      name: :"t06_broker_#{System.unique_integer([:positive])}",
      event_log: log,
      redactor: redactor,
      token_dir: token_dir,
      tree_check: :skip,
      executor: fake_executor()
    ]

    {:ok, server} =
      ChannelTask.start_serve(
        socket_path: Path.join(dir, "channel.sock"),
        broker_opts: broker_opts
      )

    on_exit(fn ->
      try do
        :gen_tcp.close(server.listen)
      catch
        _, _ -> :ok
      end

      if Process.alive?(server.broker) do
        try do
          GenServer.stop(server.broker)
        catch
          _, _ -> :ok
        end
      end

      if Process.alive?(server.reader), do: Process.exit(server.reader, :kill)
    end)

    Map.merge(server, %{log: log, token_dir: token_dir})
  end

  defp fake_executor, do: fn _job, _ctx -> {:ok, %{"verdict" => "PASS", "tests_run" => 9}} end

  defp ask(socket_path, payload) do
    {:ok, socket} = :gen_tcp.connect({:local, socket_path}, 0, [:binary, active: false])
    :ok = :gen_tcp.send(socket, JSON.encode!(payload) <> "\n")
    {:ok, line} = :gen_tcp.recv(socket, 0, 5_000)
    :gen_tcp.close(socket)
    JSON.decode!(String.trim(line))
  end

  defp script!(dir, name, body) do
    path = Path.join(dir, name)
    File.write!(path, "#!/bin/sh\n" <> body <> "\n")
    File.chmod!(path, 0o755)
    path
  end
end
