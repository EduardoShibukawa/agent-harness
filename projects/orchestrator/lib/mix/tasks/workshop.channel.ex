defmodule Mix.Tasks.Workshop.Channel do
  @moduledoc """
  Owner-run host for the SPEC-H67 channel. `serve` listens on a Unix domain socket, checks
  the peer and socket permissions, forwards a JSON-line `{"token": ..., "request": {...}}` to
  `Workshop.Channel.Broker` and replies with a JSON receipt. `mint` prints a single-use
  dispatch token. `install-launchd` prints or copies the LaunchAgent plist; it never runs
  `launchctl` itself.
  """
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Owner channel host, token mint and launchd plist"

  alias Workshop.Channel.{Broker, Peer, Token}
  alias Workshop.State.{EventLog, Redactor}

  @socket "~/Library/Application Support/hkit/channel/channel.sock"
  @plist "priv/channel/com.hkit.channel.plist"

  @switches [
    task_id: :string,
    role: :string,
    job: :string,
    ttl_ms: :integer,
    install: :boolean,
    socket: :string,
    repo: :string,
    worktrees_root: :string,
    token_dir: :string
  ]

  @impl Mix.Task
  def run(args) do
    {opts, positional, _invalid} = OptionParser.parse(args, strict: @switches)

    case positional do
      ["serve"] -> serve(opts)
      ["mint"] -> print_token(opts)
      ["install-launchd"] -> install_launchd(opts)
      _other -> Mix.raise("usage: mix workshop.channel serve|mint|install-launchd")
    end
  end

  @spec start_serve(keyword()) :: {:ok, map()} | {:error, term()}
  def start_serve(opts) do
    socket_path = Keyword.get(opts, :socket_path, default_socket_path())

    with :ok <- ensure_socket_dir(socket_path),
         {:ok, broker} <- Broker.start_link(Keyword.get(opts, :broker_opts, [])),
         {:ok, listen} <- listen(socket_path) do
      File.chmod!(socket_path, 0o600)
      reader = spawn(fn -> accept_loop(listen, broker, socket_path) end)
      {:ok, %{socket_path: socket_path, broker: broker, listen: listen, reader: reader}}
    end
  end

  @spec mint(keyword()) :: {:ok, String.t()} | {:error, term()}
  def mint(opts) do
    with {:ok, task_id} <- fetch(opts, :task_id),
         {:ok, role} <- fetch(opts, :role),
         {:ok, job} <- fetch(opts, :job) do
      claims = %{task_id: task_id, role: role, dispatch_id: random_id(), job_kinds: [job]}
      dir = Keyword.get(opts, :token_dir)

      case Keyword.get(opts, :ttl_ms) do
        nil -> Token.mint(claims, dir: dir)
        ttl_ms -> Token.mint(claims, dir: dir, ttl_ms: ttl_ms)
      end
    end
  end

  @spec install_launchd(keyword()) :: {:ok, String.t()}
  def install_launchd(opts) do
    source = plist_path()

    if Keyword.get(opts, :install, false) do
      dest = Path.expand("~/Library/LaunchAgents/com.hkit.channel.plist")
      File.mkdir_p!(Path.dirname(dest))
      File.write!(dest, render_plist(File.read!(source)))
      IO.puts("installed #{dest}")
      IO.puts("run manually: launchctl bootstrap gui/$(id -u) #{dest}")
    else
      IO.puts("plist: #{source}")
      IO.puts("install: mix workshop.channel install-launchd --install")
    end

    {:ok, source}
  end

  defp serve(opts) do
    ensure_owner!()

    broker_opts = [
      repo: resolve_repo(opts),
      worktrees_root: Keyword.get(opts, :worktrees_root),
      token_dir: Keyword.get(opts, :token_dir),
      event_log: EventLog,
      redactor: Redactor
    ]

    socket_path = Keyword.get(opts, :socket, default_socket_path())
    {:ok, server} = start_serve(socket_path: socket_path, broker_opts: broker_opts)
    IO.puts("workshop.channel listening at #{server.socket_path}")
    Process.sleep(:infinity)
  end

  defp print_token(opts) do
    case mint(opts) do
      {:ok, token} -> IO.puts(token)
      {:error, reason} -> Mix.raise("mint failed: #{inspect(reason)}")
    end
  end

  defp ensure_owner! do
    shimmed? =
      System.get_env("HKIT_SHIM") == "1" or (System.get_env("SANDBOX_PROFILE") || "") != ""

    if shimmed?, do: Mix.raise("refusing to serve from a shimmed or sandboxed shell (owner only)")
  end

  defp accept_loop(listen, broker, socket_path) do
    case :gen_tcp.accept(listen) do
      {:ok, socket} ->
        handle(socket, broker, socket_path)
        accept_loop(listen, broker, socket_path)

      {:error, :closed} ->
        :ok

      {:error, _reason} ->
        accept_loop(listen, broker, socket_path)
    end
  end

  defp handle(socket, broker, socket_path) do
    result =
      with :ok <- peer_check(socket_path),
           {:ok, line} <- :gen_tcp.recv(socket, 0, 5_000),
           {:ok, %{"token" => token, "request" => request}} when is_binary(token) <-
             JSON.decode(String.trim(line)) do
        Broker.submit(request, token, name: broker)
      else
        {:error, code} -> {:error, code}
        _other -> {:error, :CHANNEL_JOB_DENIED}
      end

    :gen_tcp.send(socket, JSON.encode!(encode_reply(result)) <> "\n")
    :gen_tcp.close(socket)
  end

  # `gen_tcp` exposes no peer credentials, so the transport default is the owner uid; the
  # socket and directory modes are the second, fail-closed gate.
  defp peer_check(socket_path) do
    owner = Peer.owner_uid()

    if Peer.authorize(owner, owner) == :ok and Peer.socket_permissions_ok?(socket_path),
      do: :ok,
      else: {:error, :CHANNEL_PEER_DENIED}
  end

  defp encode_reply({:ok, receipt}), do: receipt
  defp encode_reply({:error, code}), do: %{"error" => to_string(code)}

  defp listen(socket_path) do
    :gen_tcp.listen(0, [:binary, active: false, packet: :line, ifaddr: {:local, socket_path}])
  end

  defp ensure_socket_dir(socket_path) do
    dir = Path.dirname(socket_path)
    File.mkdir_p!(dir)
    File.chmod!(dir, 0o700)
    if File.exists?(socket_path), do: File.rm!(socket_path)
    :ok
  end

  defp fetch(opts, key) do
    case Keyword.get(opts, key) do
      value when is_binary(value) and value != "" -> {:ok, value}
      _other -> {:error, {:missing, key}}
    end
  end

  defp resolve_repo(opts), do: Keyword.get(opts, :repo) || git_toplevel() || File.cwd!()

  defp git_toplevel do
    case System.cmd("git", ["rev-parse", "--show-toplevel"], stderr_to_stdout: true) do
      {out, 0} -> String.trim(out)
      _other -> nil
    end
  end

  defp render_plist(body) do
    body
    |> String.replace("__HKIT_PINNED_REPO__", git_toplevel() || File.cwd!())
    |> String.replace("__HKIT_HOME__", System.user_home!())
  end

  defp plist_path, do: Application.app_dir(:workshop, @plist)
  defp default_socket_path, do: Path.expand(@socket)
  defp random_id, do: :crypto.strong_rand_bytes(8) |> Base.encode16(case: :lower)
end
