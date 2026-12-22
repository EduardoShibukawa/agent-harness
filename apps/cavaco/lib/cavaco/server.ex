defmodule Cavaco.Server do
  @moduledoc """
  Unix-domain-socket server for the agent-first API (SPEC-H73 T05).

  Listens on a socket (mode 0600 inside a 0700 directory, default under the
  user's cavaco root), accepts one JSON-line request per connection, dispatches
  to the in-memory task registry, and replies with a JSON-line response.

  Methods: `submit`, `status`, `inbox`, `stream`, `answer`, `cancel`.
  """

  use GenServer

  @default_socket Path.expand("~/.cavaco/cavaco.sock")

  # ---------------------------------------------------------------------------
  # Public API
  # ---------------------------------------------------------------------------

  @spec start_link(keyword()) :: GenServer.on_start()
  def start_link(opts \\ []) do
    GenServer.start_link(__MODULE__, opts, Keyword.take(opts, [:name]))
  end

  @spec socket_path(GenServer.server()) :: String.t()
  def socket_path(server), do: GenServer.call(server, :socket_path)

  @spec submit(GenServer.server(), map()) :: {:ok, map()} | {:error, term(), term()}
  def submit(server, params) when is_map(params), do: GenServer.call(server, {:submit, params})

  @spec status(GenServer.server(), term()) :: {:ok, map()} | {:error, term(), term()}
  def status(server, id), do: GenServer.call(server, {:status, id})

  @spec inbox(GenServer.server(), term()) :: {:ok, map()} | {:error, term(), term()}
  def inbox(server, cursor \\ 0), do: GenServer.call(server, {:inbox, cursor})

  @spec answer(GenServer.server(), term(), term()) :: {:ok, map()} | {:error, term(), term()}
  def answer(server, id, answer), do: GenServer.call(server, {:answer, id, answer})

  @spec cancel(GenServer.server(), term()) :: {:ok, map()} | {:error, term(), term()}
  def cancel(server, id), do: GenServer.call(server, {:cancel, id})

  @spec append_events(GenServer.server(), term(), [map()]) :: :ok | {:error, term(), term()}
  def append_events(server, id, events), do: GenServer.call(server, {:append_events, id, events})

  @spec complete(GenServer.server(), term(), [map()], term()) :: :ok | {:error, term(), term()}
  def complete(server, id, events, result),
    do: GenServer.call(server, {:complete, id, events, result})

  # ---------------------------------------------------------------------------
  # GenServer
  # ---------------------------------------------------------------------------

  @impl true
  def init(opts) do
    {socket_path, explicit?} =
      case Keyword.fetch(opts, :socket_path) do
        {:ok, path} -> {path, true}
        :error -> {@default_socket, false}
      end

    protected_dir? =
      Keyword.get(
        opts,
        :protected_dir,
        not explicit? or Path.dirname(socket_path) == Path.dirname(@default_socket)
      )

    ensure_socket_dir(socket_path, protected_dir?)

    if File.exists?(socket_path) do
      File.rm(socket_path)
    end

    # The socket is created inside a 0700 user-owned dir for the default case,
    # which closes the listen->chmod race for other users. We still chmod 0600
    # after listen and before accepting connections.
    {:ok, listen} =
      :gen_tcp.listen(0, [:binary, active: false, packet: :line, ifaddr: {:local, socket_path}])

    File.chmod!(socket_path, 0o600)

    state = %{
      socket_path: socket_path,
      listen: listen,
      tasks: %{},
      events: [],
      seq: 0,
      next_task: 1
    }

    server_pid = self()
    acceptor = spawn_link(fn -> accept_loop(server_pid, listen, socket_path) end)
    {:ok, Map.put(state, :acceptor, acceptor)}
  end

  @impl true
  def terminate(_reason, state) do
    :gen_tcp.close(state.listen)

    if Map.has_key?(state, :socket_path) and File.exists?(state.socket_path) do
      File.rm(state.socket_path)
    end

    :ok
  end

  @impl true
  def handle_call(:socket_path, _from, state) do
    {:reply, state.socket_path, state}
  end

  def handle_call({:submit, params}, _from, state) do
    id = state.next_task
    task = %{id: id, status: :running, params: params, events: [], result: nil, answer: nil}
    state = %{state | tasks: Map.put(state.tasks, id, task), next_task: id + 1}

    {state, _seq} = append_event(state, %{"type" => "submitted", "task_id" => id})

    server_pid = self()
    spawn(fn -> run_task(server_pid, id, params) end)

    {:reply, {:ok, %{"task_id" => id, "status" => "running"}}, state}
  end

  def handle_call({:status, id}, _from, state) do
    case Map.get(state.tasks, normalize_id(id)) do
      nil ->
        {:reply, {:error, "not_found", "task not found"}, state}

      task ->
        {:reply,
         {:ok,
          %{
            "task_id" => task.id,
            "status" => to_string(task.status),
            "result" => task.result,
            "answer" => task.answer
          }}, state}
    end
  end

  def handle_call({:inbox, cursor}, _from, state) do
    cur = normalize_cursor(cursor)
    events = Enum.filter(state.events, fn e -> e["seq"] > cur end)
    new_cursor = if events == [], do: cur, else: List.last(events)["seq"]
    {:reply, {:ok, %{"events" => events, "cursor" => new_cursor}}, state}
  end

  def handle_call({:answer, id, answer}, _from, state) do
    case Map.get(state.tasks, normalize_id(id)) do
      nil ->
        {:reply, {:error, "not_found", "task not found"}, state}

      task ->
        task = %{task | answer: answer}
        state = %{state | tasks: Map.put(state.tasks, task.id, task)}

        {:reply,
         {:ok, %{"task_id" => task.id, "status" => to_string(task.status), "answer" => answer}},
         state}
    end
  end

  def handle_call({:cancel, id}, _from, state) do
    case Map.get(state.tasks, normalize_id(id)) do
      nil ->
        {:reply, {:error, "not_found", "task not found"}, state}

      task ->
        task = %{task | status: :cancelled}
        state = %{state | tasks: Map.put(state.tasks, task.id, task)}

        {:reply, {:ok, %{"task_id" => task.id, "status" => "cancelled"}}, state}
    end
  end

  def handle_call({:append_events, id, events}, _from, state) do
    id = normalize_id(id)

    case Map.get(state.tasks, id) do
      nil ->
        {:reply, {:error, "not_found", "task not found"}, state}

      task ->
        state =
          Enum.reduce(events, state, fn e, acc ->
            {acc2, _seq} = append_event(acc, Map.put(e, "task_id", id))
            acc2
          end)

        task = %{task | events: task.events ++ events}
        state = %{state | tasks: Map.put(state.tasks, id, task)}
        {:reply, :ok, state}
    end
  end

  def handle_call({:complete, id, events, result}, _from, state) do
    id = normalize_id(id)

    case Map.get(state.tasks, id) do
      nil ->
        {:reply, {:error, "not_found", "task not found"}, state}

      task ->
        state =
          Enum.reduce(events, state, fn e, acc ->
            {acc2, _seq} = append_event(acc, Map.put(e, "task_id", id))
            acc2
          end)

        task = %{task | status: :completed, result: result, events: task.events ++ events}
        state = %{state | tasks: Map.put(state.tasks, id, task)}
        {:reply, :ok, state}
    end
  end

  # ---------------------------------------------------------------------------
  # Internals
  # ---------------------------------------------------------------------------

  defp run_task(server, id, params) do
    events = [
      %{"type" => "started", "task_id" => id},
      %{"type" => "progress", "task_id" => id, "step" => 1}
    ]

    Cavaco.Server.append_events(server, id, events)

    result = %{
      "task_id" => id,
      "prompt" => param(params, "prompt") || param(params, :prompt),
      "status" => "completed"
    }

    final_events = [%{"type" => "completed", "task_id" => id}]
    Cavaco.Server.complete(server, id, final_events, result)
  end

  defp param(params, key) when is_map(params) do
    Map.get(params, key) || Map.get(params, to_string(key))
  end

  defp append_event(state, event) do
    seq = state.seq + 1
    ev = Map.merge(event, %{"seq" => seq})
    {%{state | events: state.events ++ [ev], seq: seq}, seq}
  end

  defp normalize_id(id) when is_integer(id), do: id

  defp normalize_id(id) when is_binary(id) do
    case Integer.parse(id) do
      {n, ""} -> n
      _ -> id
    end
  end

  defp normalize_id(id), do: id

  defp normalize_cursor(cursor) when is_integer(cursor), do: cursor

  defp normalize_cursor(cursor) when is_binary(cursor) do
    case Integer.parse(cursor) do
      {n, ""} -> n
      _ -> 0
    end
  end

  defp normalize_cursor(_), do: 0

  defp ensure_socket_dir(socket_path, protected_dir?) do
    dir = Path.dirname(socket_path)

    if protected_dir? do
      ensure_protected_dir!(dir)
    else
      created? = not File.dir?(dir)
      File.mkdir_p!(dir)

      # Only tighten a directory we created; shared dirs such as /tmp are not ours to chmod.
      if created?, do: File.chmod!(dir, 0o700)
      :ok
    end
  end

  defp ensure_protected_dir!(dir) do
    existed? = File.dir?(dir)

    unless existed? do
      File.mkdir_p!(dir)
    end

    stat = File.stat!(dir)

    case System.cmd("id", ["-u"]) do
      {uid_str, 0} ->
        uid = uid_str |> String.trim() |> String.to_integer()

        if stat.uid != uid do
          raise "refusing to start cavaco server: socket dir #{dir} is owned by uid #{stat.uid}, expected uid #{uid}"
        end

      _ ->
        raise "refusing to start cavaco server: unable to determine current uid"
    end

    # Always enforce 0700 on the default/protected socket dir, even if it already existed.
    File.chmod!(dir, 0o700)
    :ok
  end

  defp accept_loop(server, listen, socket_path) do
    case :gen_tcp.accept(listen) do
      {:ok, socket} ->
        spawn(fn -> handle_connection(server, socket, socket_path) end)
        accept_loop(server, listen, socket_path)

      {:error, :closed} ->
        :ok

      {:error, _reason} ->
        accept_loop(server, listen, socket_path)
    end
  end

  defp handle_connection(server, socket, socket_path) do
    with :ok <- peer_check(socket_path),
         {:ok, line} <- :gen_tcp.recv(socket, 0, 5_000) do
      case decode_request(line) do
        {:ok, %{"id" => id, "method" => method, "params" => params}} ->
          if method == "stream" do
            stream_events(server, socket, id, params)
          else
            result = dispatch(server, method, params)
            send_response(socket, id, result)
          end

        {:ok, %{"id" => id, "method" => method}} ->
          if method == "stream" do
            stream_events(server, socket, id, %{})
          else
            result = dispatch(server, method, %{})
            send_response(socket, id, result)
          end

        {:error, reason} ->
          send_response(socket, nil, {:error, "bad_request", to_string(reason)})
      end
    else
      {:error, _reason} ->
        :ok
    end

    :gen_tcp.close(socket)
  end

  defp dispatch(server, "submit", params) when is_map(params) do
    Cavaco.Server.submit(server, params)
  end

  defp dispatch(server, "status", %{"id" => id}) do
    Cavaco.Server.status(server, id)
  end

  defp dispatch(server, "status", %{"task_id" => id}) do
    Cavaco.Server.status(server, id)
  end

  defp dispatch(server, "inbox", params) when is_map(params) do
    cursor = Map.get(params, "cursor", Map.get(params, :cursor, 0))
    Cavaco.Server.inbox(server, cursor)
  end

  defp dispatch(server, "inbox", nil) do
    Cavaco.Server.inbox(server, 0)
  end

  defp dispatch(server, "answer", %{"id" => id, "answer" => answer}) do
    Cavaco.Server.answer(server, id, answer)
  end

  defp dispatch(server, "answer", %{"task_id" => id, "answer" => answer}) do
    Cavaco.Server.answer(server, id, answer)
  end

  defp dispatch(server, "cancel", %{"id" => id}) do
    Cavaco.Server.cancel(server, id)
  end

  defp dispatch(server, "cancel", %{"task_id" => id}) do
    Cavaco.Server.cancel(server, id)
  end

  defp dispatch(_server, method, _params) when not is_binary(method) do
    {:error, "bad_args", "method must be a string"}
  end

  defp dispatch(_server, _method, params) when not is_map(params) and not is_nil(params) do
    {:error, "bad_args", "params must be an object"}
  end

  defp dispatch(_server, unknown, _params) do
    {:error, "unknown_method", "unknown method: #{inspect(unknown)}"}
  end

  defp stream_events(server, socket, req_id, params) do
    params = if is_map(params), do: params, else: %{}
    cursor = Map.get(params, "cursor", Map.get(params, :cursor, 0))
    task_id = Map.get(params, "task_id", Map.get(params, "id", Map.get(params, :task_id)))
    task_id = if task_id == nil, do: nil, else: normalize_id(task_id)

    stream_loop(server, socket, req_id, task_id, normalize_cursor(cursor), 0)
  end

  defp stream_loop(server, socket, req_id, task_id, cursor, iterations) do
    if iterations > 200 do
      send_response(socket, req_id, {:error, "timeout", "stream timed out"})
      :ok
    else
      {:ok, %{"events" => events, "cursor" => new_cursor}} = Cavaco.Server.inbox(server, cursor)

      filtered =
        if task_id == nil do
          events
        else
          Enum.filter(events, fn e -> normalize_id(Map.get(e, "task_id")) == task_id end)
        end

      Enum.each(filtered, fn e ->
        :gen_tcp.send(socket, JSON.encode!(%{"id" => req_id, "ok" => true, "event" => e}) <> "\n")
      end)

      status =
        if task_id == nil do
          "completed"
        else
          case Cavaco.Server.status(server, task_id) do
            {:ok, %{"status" => s}} -> s
            _ -> "unknown"
          end
        end

      if status in ["completed", "cancelled", "failed", "unknown"] do
        :gen_tcp.send(
          socket,
          JSON.encode!(%{"id" => req_id, "ok" => true, "result" => %{"status" => status}}) <> "\n"
        )
      else
        Process.sleep(25)
        stream_loop(server, socket, req_id, task_id, new_cursor, iterations + 1)
      end
    end
  end

  defp send_response(socket, id, {:ok, result}) do
    :gen_tcp.send(socket, JSON.encode!(%{"id" => id, "ok" => true, "result" => result}) <> "\n")
  end

  defp send_response(socket, id, {:error, code, message}) do
    :gen_tcp.send(socket, JSON.encode!(%{"id" => id, "ok" => false, "error" => code}) <> "\n")
    _ = message
    :ok
  end

  defp decode_request(line) do
    case JSON.decode(String.trim(line)) do
      {:ok, %{"id" => id, "method" => method} = req} ->
        params = Map.get(req, "params", %{})
        {:ok, %{"id" => id, "method" => method, "params" => params}}

      {:ok, _} ->
        {:error, :bad_request}

      {:error, _} ->
        {:error, :bad_json}
    end
  end

  defp current_uid do
    case System.cmd("id", ["-u"], stderr_to_stdout: true) do
      {out, 0} ->
        case Integer.parse(String.trim(out)) do
          {n, ""} -> n
          _ -> nil
        end

      _ ->
        nil
    end
  rescue
    _ -> nil
  end

  defp peer_check(socket_path) do
    case File.stat(socket_path) do
      {:ok, stat} ->
        current_uid = current_uid()

        if current_uid == nil or stat.uid == current_uid do
          :ok
        else
          {:error, :peer_denied}
        end

      {:error, _} ->
        :ok
    end
  end
end
