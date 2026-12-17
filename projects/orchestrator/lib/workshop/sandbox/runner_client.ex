defmodule Workshop.Sandbox.RunnerClient do
  @moduledoc """
  Manages a runner process with bidirectional JSON-lines communication over stdio.
  A shell wrapper scrubs the environment, applies rlimits and execs under the OS sandbox;
  it never falls back to an unsandboxed runner.
  BEAM port children lead their own process group (erl_child_setup), so -pid targets only the runner.
  """

  use GenServer

  alias Workshop.Sandbox.OsProfile

  @default_timeout_ms 30_000
  @ulimit_v_kb 8_388_608
  @ulimit_t_sec 30

  @type state :: %{
          port: Port.t(),
          buffer: String.t(),
          pending_requests: map(),
          timeout_ref: reference() | nil,
          result: {:ok, term()} | {:error, String.t()} | nil,
          caller: {:pid, reference()} | nil,
          script_path: String.t(),
          wrapper_path: String.t(),
          run_tmp: String.t(),
          sandbox_error: boolean(),
          os_pid: integer() | nil,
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

    case GenServer.start(__MODULE__, {script_source, ctx, opts}, []) do
      {:ok, pid} ->
        # Use longer timeout for GenServer.call so runner's timeout handler can reply
        GenServer.call(pid, :run, timeout_ms + 1000)

      {:error, reason} ->
        {:error, "SANDBOX_DENIED: #{inspect(reason)}"}
    end
  end

  @impl GenServer
  def init({script_source, ctx, opts}) do
    timeout_ms = Keyword.get(opts, :timeout_ms, @default_timeout_ms)
    on_spawn = Keyword.get(opts, :on_spawn)

    launcher =
      case Keyword.get(opts, :launcher) do
        nil -> :os_sandbox
        value -> value
      end

    run_tmp =
      Path.join([
        System.tmp_dir!(),
        "hkit_run_#{:rand.bytes(8) |> Base.encode16(case: :lower)}"
      ])

    File.mkdir_p!(run_tmp)
    script_path = Path.join(run_tmp, "script.exs")
    wrapper_path = Path.join(run_tmp, "wrapper.sh")
    File.write!(script_path, script_source)

    elixir_path =
      case System.find_executable("elixir") do
        nil -> raise "elixir is unavailable in PATH"
        path -> path
      end

    elixir_root = elixir_path |> Path.dirname() |> Path.dirname()

    erl_root = to_string(:code.root_dir())

    ebin_paths = get_all_ebin_paths()

    runner_args =
      Enum.flat_map(ebin_paths, fn path -> ["-pa", path] end) ++
        ["-e", "Workshop.Sandbox.RunnerMain.main()"]

    app_root = Application.app_dir(:workshop) |> Path.dirname()

    case launch_command(
           launcher,
           opts,
           ctx.worktree || ".",
           run_tmp,
           elixir_root,
           erl_root,
           app_root
         ) do
      {:error, detail} ->
        File.rm_rf(run_tmp)
        {:stop, {:sandbox_denied, detail}}

      {:ok, prefix} ->
        env =
          OsProfile.runner_env(run_tmp, script_path, [
            Path.dirname(elixir_path),
            Path.dirname(System.find_executable("erl") || "")
          ])
          |> Enum.map_join(" ", fn {key, value} -> "#{key}=#{shell_quote(value)}" end)

        prefix_str = Enum.map_join(prefix, " ", &shell_quote/1)
        runner_args_str = Enum.map_join(runner_args, " ", &shell_quote/1)

        ulimits =
          "ulimit -v #{@ulimit_v_kb} 2>/dev/null || true\nulimit -t #{@ulimit_t_sec} 2>/dev/null || true\n"

        wrapper_content =
          "#!/bin/sh\n" <>
            ulimits <>
            "exec /usr/bin/env -i #{env} " <>
            "#{prefix_str} #{shell_quote(elixir_path)} #{runner_args_str}\n"

        File.write!(wrapper_path, wrapper_content)
        File.chmod!(wrapper_path, 0o755)

        port =
          Port.open({:spawn_executable, wrapper_path}, [
            :binary,
            {:line, 65_536},
            {:cd, run_tmp},
            :exit_status,
            :use_stdio,
            :stderr_to_stdout
          ])

        {:os_pid, os_pid} = :erlang.port_info(port, :os_pid)

        if on_spawn, do: on_spawn.(os_pid)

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
          run_tmp: run_tmp,
          sandbox_error: false,
          os_pid: os_pid,
          last_response: nil,
          ctx: ctx,
          on_spawn: on_spawn
        }

        {:ok, state}
    end
  end

  # :direct exists only in the test build; production builds reject it below.
  if Mix.env() == :test do
    defp launch_command(:direct, _opts, _worktree, _run_tmp, _elixir_root, _erl_root, _app_root),
      do: {:ok, []}
  end

  defp launch_command(:os_sandbox, opts, worktree, run_tmp, elixir_root, erl_root, app_root) do
    binary = OsProfile.binary(opts)

    if OsProfile.available?(binary) do
      case OsProfile.sandbox_command(opts, worktree, run_tmp, elixir_root, erl_root, app_root) do
        nil ->
          {:error, "SANDBOX_DENIED: unsupported sandbox OS #{inspect(OsProfile.os())}}"}

        command ->
          {:ok, command}
      end
    else
      {:error, "sandbox binary #{binary} is unavailable"}
    end
  end

  defp launch_command(other, _opts, _worktree, _run_tmp, _elixir_root, _erl_root, _app_root) do
    {:error, "SANDBOX_DENIED: unknown launcher #{inspect(other)}"}
  end

  @impl GenServer
  def handle_call(:run, from, state) do
    case state.result do
      nil ->
        {:noreply, %{state | caller: from}}

      result ->
        GenServer.reply(from, result)
        {:stop, :normal, state}
    end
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
    if status == 71 or state.sandbox_error do
      File.rm_rf(state.run_tmp)
      denial = {:error, "SANDBOX_DENIED: sandbox could not be applied"}

      if state.caller do
        GenServer.reply(state.caller, denial)
        {:stop, :normal, state}
      else
        {:noreply, %{state | result: denial}}
      end
    else
      failure = {:error, "RUNNER_FAILED: status #{status}"}
      File.rm_rf(state.run_tmp)

      if state.caller do
        GenServer.reply(state.caller, failure)
        {:stop, :normal, state}
      else
        {:noreply, %{state | result: failure}}
      end
    end
  end

  @impl GenServer
  def handle_info(:timeout, state) do
    # BEAM port children lead their own process group (erl_child_setup), so -pid targets only the runner
    if state.os_pid do
      System.cmd("kill", ["-KILL", "-#{state.os_pid}"], stderr_to_stdout: true)
    end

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

    cond do
      line == "" ->
        {:noreply, state}

      String.contains?(line, "sandbox_apply") or String.contains?(line, "SANDBOX_DENIED") ->
        {:noreply, %{state | sandbox_error: true}}

      true ->
        case JSON.decode(line) do
          {:ok, request} when is_map(request) ->
            handle_capability_request(request, state)

          {:ok, _} ->
            # Ignore JSON that is not a capability request
            {:noreply, state}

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

      File.rm_rf(state.run_tmp)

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

  defp shell_quote(value) do
    "'" <> String.replace(value, "'", "'\\\\''") <> "'"
  end

  defp split_lines(buffer) do
    parts = String.split(buffer, "\n", parts: :infinity)
    lines = Enum.drop(parts, -1)
    remainder = List.last(parts)
    {lines, remainder}
  end
end
