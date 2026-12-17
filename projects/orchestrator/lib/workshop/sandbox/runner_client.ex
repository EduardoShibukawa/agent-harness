defmodule Workshop.Sandbox.RunnerClient do
  @moduledoc """
  Manages a runner process with bidirectional JSON-lines communication over stdio.
  Uses a shell wrapper for environment setup and Port for communication.
  Process-group kill on timeout via OS PID from port.
  """

  use GenServer

  @default_timeout_ms 30_000

  @type state :: %{
          port: Port.t(),
          buffer: String.t(),
          pending_requests: map(),
          timeout_ref: reference() | nil,
          result: {:ok, term()} | {:error, String.t()} | nil,
          caller: {:pid, reference()} | nil,
          script_path: String.t(),
          wrapper_path: String.t(),
          os_pid: integer() | nil,
          pgid: integer() | nil,
          last_response: term() | nil,
          ctx: map(),
          on_spawn: (integer() -> :ok) | nil
        }

  @spec start_link(String.t(), map(), keyword()) :: GenServer.on_start()
  def start_link(script_source, ctx, opts \\ []) do
    GenServer.start_link(__MODULE__, {script_source, ctx, opts}, [])
  end

  @spec run(String.t(), map(), keyword()) :: {:ok, term()} | {:error, String.t()}
  def run(script_source, ctx, opts \\ []) do
    timeout_ms = Keyword.get(opts, :timeout_ms, @default_timeout_ms)
    {:ok, pid} = GenServer.start_link(__MODULE__, {script_source, ctx, opts}, [])
    # Use longer timeout for GenServer.call so runner's timeout handler can reply
    GenServer.call(pid, :run, timeout_ms + 1000)
  end

  @impl GenServer
  def init({script_source, ctx, opts}) do
    timeout_ms = Keyword.get(opts, :timeout_ms, @default_timeout_ms)
    on_spawn = Keyword.get(opts, :on_spawn)

    # Write script to temp file
    tmp_dir = System.tmp_dir!()

    script_path =
      Path.join([tmp_dir, "runner_script_#{:rand.bytes(8) |> Base.encode16(case: :lower)}.exs"])

    :ok = File.write(script_path, script_source)

    # Resolve absolute path to elixir
    elixir_path =
      case System.find_executable("elixir") do
        nil -> {:stop, {:error, :runner_unavailable}}
        path -> path
      end

    # Get all ebin paths for the current environment
    ebin_paths = get_all_ebin_paths()

    # Build runner args: -pa for each ebin path, then -e with entry point
    runner_args =
      Enum.flat_map(ebin_paths, fn path -> ["-pa", path] end) ++
        ["-e", "Workshop.Sandbox.RunnerMain.main()"]

    # Create shell wrapper for environment setup
    # Use 'exec' to replace shell with elixir, and set up process group handling
    wrapper_path =
      Path.join([tmp_dir, "runner_wrapper_#{:rand.bytes(8) |> Base.encode16(case: :lower)}.sh"])

    wrapper_content = """
    #!/bin/sh
    export RUNNER_SCRIPT_PATH="#{script_path}"
    # Create new process group so we can kill the whole group on timeout
    # On macOS/BSD, use 'setsid' if available, otherwise the shell will be the group leader
    exec "#{elixir_path}" #{Enum.map_join(runner_args, " ", fn arg -> "\"#{arg}\"" end)}
    """

    File.write!(wrapper_path, wrapper_content)
    File.chmod!(wrapper_path, 0o755)

    # Launch via shell wrapper for proper stdio communication
    port =
      Port.open({:spawn_executable, wrapper_path}, [
        :binary,
        {:line, 65_536},
        :exit_status,
        :use_stdio,
        :stderr_to_stdout
      ])

    # Get OS PID for the wrapper process
    {:os_pid, os_pid} = :erlang.port_info(port, :os_pid)

    # Get process group ID (PGID) for process-group kill on timeout
    pgid = get_pgid(os_pid)

    # Notify test/caller of the spawned PID if callback provided
    if on_spawn do
      on_spawn.(os_pid)
    end

    # Set timeout timer
    timeout_ref = Process.send_after(self(), :timeout, timeout_ms)

    state = %{
      port: port,
      buffer: "",
      pending_requests: %{},
      timeout_ref: timeout_ref,
      result: nil,
      caller: nil,
      script_path: script_path,
      wrapper_path: wrapper_path,
      os_pid: os_pid,
      pgid: pgid,
      last_response: nil,
      ctx: ctx,
      on_spawn: on_spawn
    }

    {:ok, state}
  end

  @impl GenServer
  def handle_call(:run, from, state) do
    {:noreply, %{state | caller: from}}
  end

  @impl GenServer
  def handle_info({_port, {:data, {:eol, line}}}, state) do
    handle_runner_line(line, state)
  end

  @impl GenServer
  def handle_info({_port, {:data, data}}, state) when is_binary(data) do
    buffer = state.buffer <> data
    {lines, new_buffer} = split_lines(buffer)

    new_state =
      Enum.reduce(lines, state, fn line, acc ->
        handle_runner_line(line, acc)
      end)

    {:noreply, %{new_state | buffer: new_buffer}}
  end

  @impl GenServer
  def handle_info({_port, {:exit_status, 0}}, state) do
    finalize_runner(state)
  end

  @impl GenServer
  def handle_info({_port, {:exit_status, status}}, state) do
    {:stop, {:error, "runner exited with status #{status}"}, state}
  end

  @impl GenServer
  def handle_info(:timeout, state) do
    # Kill entire process group on timeout
    kill_process_group(state.pgid)

    try do
      Port.close(state.port)
    rescue
      ArgumentError -> :ok
    end

    # Reply to caller before stopping
    if state.caller do
      GenServer.reply(state.caller, {:error, "runner timed out"})
    end

    {:stop, :normal, state}
  end

  @impl GenServer
  def handle_info({:capability_response, request_id, response}, state) do
    # response can be {:ok, map}, {:error, reason}, or map directly (from Registry.call)
    response_map =
      case response do
        {:ok, map} when is_map(map) -> map
        {:error, _reason} -> %{}
        # Registry.call returns map directly
        map when is_map(map) -> map
        _ -> %{}
      end

    response_json = JSON.encode!(response_map) <> "\n"
    Port.command(state.port, response_json)

    new_pending = Map.delete(state.pending_requests, request_id)

    # Store this response as the last response (will be returned if runner exits)
    new_state = %{state | pending_requests: new_pending, last_response: response_map}

    if new_pending == %{} and state.result != nil do
      finalize_runner(new_state)
    else
      {:noreply, new_state}
    end
  end

  defp handle_runner_line(line, state) do
    line = String.trim(line)

    if line == "" do
      {:noreply, state}
    else
      case JSON.decode(line) do
        {:ok, request} ->
          handle_capability_request(request, state)

        {:error, _} ->
          # Ignore invalid JSON
          {:noreply, state}
      end
    end
  end

  defp handle_capability_request(request, state) do
    request_id = Map.get(request, "id")
    cap_name = Map.get(request, "cap")
    cap_version = Map.get(request, "v")
    cap_args = Map.get(request, "args", %{})

    if is_nil(request_id) or is_nil(cap_name) do
      {:noreply, state}
    else
      ctx = build_ctx(state)

      full_request = %{
        "id" => request_id,
        "cap" => cap_name,
        "v" => cap_version,
        "args" => cap_args
      }

      new_pending = Map.put(state.pending_requests, request_id, :waiting)

      # Capture the GenServer PID to send response back
      caller_pid = self()

      Task.start_link(fn ->
        response = Workshop.Sandbox.Host.handle_request(full_request, ctx)
        send(caller_pid, {:capability_response, request_id, response})
      end)

      {:noreply, %{state | pending_requests: new_pending}}
    end
  end

  defp finalize_runner(state) do
    if state.timeout_ref do
      :erlang.cancel_timer(state.timeout_ref)
    end

    if state.pending_requests == %{} do
      # Port may already be closed by the time we get here
      try do
        Port.close(state.port)
      rescue
        ArgumentError -> :ok
      end

      File.rm(state.script_path)
      File.rm(state.wrapper_path)

      # Use last_response as result if available, otherwise result, otherwise error
      final_result =
        cond do
          !is_nil(state.last_response) -> {:ok, state.last_response}
          !is_nil(state.result) -> state.result
          true -> {:error, "runner completed without result"}
        end

      if state.caller do
        GenServer.reply(state.caller, final_result)
      end

      {:stop, :normal, state}
    else
      {:noreply, %{state | result: :waiting}}
    end
  end

  defp get_all_ebin_paths do
    # Get ebin paths for all loaded applications
    :application.loaded_applications()
    |> Enum.map(fn {app, _vsn, _desc} ->
      try do
        app_dir_result = Application.app_dir(app, "ebin")

        path =
          cond do
            is_binary(app_dir_result) -> app_dir_result
            is_binary(elem(app_dir_result, 1)) -> elem(app_dir_result, 1)
            true -> nil
          end

        if is_binary(path) do
          path
        else
          case :code.lib_dir(app) do
            {:ok, path} when is_list(path) -> List.to_string(path)
            {:ok, path} -> to_string(path)
            path when is_list(path) -> List.to_string(path)
            path when is_binary(path) -> path
            _ -> nil
          end
        end
      rescue
        ArgumentError -> nil
      end
    end)
    |> Enum.filter(fn x -> is_binary(x) end)
    |> Enum.uniq()
  end

  defp build_ctx(state) do
    ctx = state.ctx

    %{
      worktree: ctx.worktree || System.get_env("PWD") || ".",
      actor: ctx.actor || "sandbox",
      task_id: ctx.task_id || "sandbox_#{:rand.bytes(4) |> Base.encode16(case: :lower)}",
      event_log: ctx.event_log || Workshop.State.EventLog,
      traceparent: ctx.traceparent || System.get_env("TRACEPARENT"),
      tracestate: ctx.tracestate || System.get_env("TRACESTATE")
    }
  end

  defp split_lines(buffer) do
    parts = String.split(buffer, "\n", parts: :infinity)
    lines = Enum.drop(parts, -1)
    remainder = List.last(parts)
    {lines, remainder}
  end

  # Get process group ID (PGID) for the given PID
  defp get_pgid(nil), do: nil

  defp get_pgid(pid) do
    # Use 'ps' to get the process group ID
    case System.cmd("ps", ["-o", "pgid=", "-p", to_string(pid)], stderr_to_stdout: true) do
      {output, 0} ->
        case Integer.parse(String.trim(output)) do
          {pgid, ""} -> pgid
          # fallback to PID if PGID parsing fails
          _ -> pid
        end

      _ ->
        # fallback to PID if ps fails
        pid
    end
  end

  # Kill entire process group by sending SIGTERM to negative PGID
  defp kill_process_group(nil), do: :ok

  defp kill_process_group(pgid) do
    # On Unix, negative PGID kills the process group
    # Use System.cmd with stderr_to_stdout to avoid charlist issues
    System.cmd("kill", ["-TERM", "-#{pgid}"], stderr_to_stdout: true)
    :ok
  end
end
