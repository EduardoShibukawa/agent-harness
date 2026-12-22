defmodule Workshop.Server do
  @moduledoc "Local Unix-socket server for Workshop (thin client target)."

  use GenServer

  @default_socket Path.expand("~/.workshop/workshop.sock")

  def start_link(opts \\ []) do
    GenServer.start_link(__MODULE__, opts, Keyword.take(opts, [:name]))
  end

  def socket_path(server), do: GenServer.call(server, :socket_path)

  @impl true
  def init(opts) do
    socket_path = Keyword.get(opts, :socket_path, @default_socket)
    File.mkdir_p!(Path.dirname(socket_path))
    File.chmod!(Path.dirname(socket_path), 0o700)
    if File.exists?(socket_path), do: File.rm(socket_path)

    {:ok, listen} =
      :gen_tcp.listen(0, [:binary, active: false, packet: :line, ifaddr: {:local, socket_path}])

    File.chmod!(socket_path, 0o600)
    state = %{socket_path: socket_path, listen: listen, tasks: %{}, events: [], seq: 0, next: 1}
    server_pid = self()
    acceptor = spawn_link(fn -> accept_loop(server_pid, listen, socket_path) end)
    {:ok, Map.put(state, :acceptor, acceptor)}
  end

  @impl true
  def terminate(_reason, state) do
    :gen_tcp.close(state.listen)
    if File.exists?(state.socket_path), do: File.rm(state.socket_path)
    :ok
  end

  @impl true
  def handle_call(:socket_path, _from, state), do: {:reply, state.socket_path, state}

  defp accept_loop(server, listen, socket_path) do
    case :gen_tcp.accept(listen) do
      {:ok, socket} ->
        spawn(fn -> handle_connection(server, socket, socket_path) end)
        accept_loop(server, listen, socket_path)

      {:error, :closed} ->
        :ok

      {:error, _} ->
        accept_loop(server, listen, socket_path)
    end
  end

  defp handle_connection(server, socket, socket_path) do
    with :ok <- peer_check(socket_path),
         {:ok, line} <- :gen_tcp.recv(socket, 0, 5_000) do
      case Workshop.Protocol.decode_request(line) do
        {:ok, %{"id" => id, "method" => method, "params" => params}} ->
          result = dispatch(server, method, params)
          send_response(socket, id, result)

        {:error, reason} ->
          send_response(socket, nil, {:error, "bad_request", to_string(reason)})
      end
    end

    :gen_tcp.close(socket)
  end

  defp dispatch(_server, "ping", _params) do
    {:ok, %{"pong" => true}}
  end

  defp dispatch(_server, "intake.normalize", params) do
    source = Map.get(params, "source")
    p = Map.get(params, "params", %{})

    case Workshop.Intake.Trigger.normalize(source, p) do
      {:ok, intent} -> {:ok, intent}
      {:error, reason} -> {:error, "intake_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "intake.approve", params) do
    draft = Map.get(params, "draft", %{})
    owner = Map.get(params, "owner")
    owners = Map.get(params, "owners", [])

    case Workshop.Intake.Align.approve(draft, owner, owners) do
      {:ok, approved} -> {:ok, approved}
      {:error, reason} -> {:error, "intake_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "intake.enqueue", params) do
    path = Map.get(params, "path")
    intent = Map.get(params, "intent", %{})

    case Workshop.Intake.Queue.enqueue(path, intent) do
      :ok -> {:ok, %{"enqueued" => true}}
      {:error, reason} -> {:error, "intake_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "intake.next_approved", params) do
    path = Map.get(params, "path")

    case Workshop.Intake.Queue.next_approved(path) do
      {:ok, intent} -> {:ok, intent}
      {:error, reason} -> {:error, "intake_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "inbox.open", params) do
    {:ok, Workshop.Inbox.open(params)}
  end

  defp dispatch(_server, "inbox.list", params) do
    path = Map.get(params, "path")
    cursor = Map.get(params, "cursor")

    case Workshop.Inbox.Store.list(path, cursor) do
      {:ok, items, next} -> {:ok, %{"items" => items, "cursor" => next}}
      {:error, reason} -> {:error, "inbox_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "inbox.cancel", params) do
    path = Map.get(params, "path")
    id = Map.get(params, "id")

    with {:ok, req} <- Workshop.Inbox.Store.find(path, id),
         {:ok, cancelled} <- Workshop.Inbox.cancel(req, Map.get(params, "actor")) do
      :ok = Workshop.Inbox.Store.update(path, id, %{"status" => "cancelled"})
      {:ok, cancelled}
    else
      {:error, reason} -> {:error, "inbox_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "inbox.expire", params) do
    path = Map.get(params, "path")
    id = Map.get(params, "id")

    with {:ok, req} <- Workshop.Inbox.Store.find(path, id),
         {:ok, expired} <- Workshop.Inbox.expire(req, Map.get(params, "actor")) do
      :ok = Workshop.Inbox.Store.update(path, id, %{"status" => "expired"})
      {:ok, expired}
    else
      {:error, reason} -> {:error, "inbox_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "intake.mark_picked", params) do
    path = Map.get(params, "path")
    id = Map.get(params, "id")

    case Workshop.Intake.Queue.mark_picked(path, id) do
      :ok -> {:ok, %{"picked" => true}}
      {:error, reason} -> {:error, "intake_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "inbox.answer", params) do
    path = Map.get(params, "path")
    id = Map.get(params, "id")
    choice = Map.get(params, "choice")
    owner = Map.get(params, "owner")

    with {:ok, req} <- Workshop.Inbox.Store.find(path, id),
         {:ok, answered} <- Workshop.Inbox.answer(req, choice, owner) do
      :ok =
        Workshop.Inbox.Store.update(path, id, %{
          "status" => "answered",
          "answer" => answered.answer
        })

      {:ok, answered}
    else
      {:error, reason} -> {:error, "inbox_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "plan.review.decide", params) do
    review = Map.get(params, "review", %{})
    decision = params |> Map.get("decision", "approve") |> to_string() |> String.to_atom()
    feedback = Map.get(params, "feedback", "")

    case Workshop.Plan.Review.decide(review, decision, feedback) do
      {:ok, r} -> {:ok, r}
      {:error, reason} -> {:error, "plan_error", to_string(reason)}
    end
  end

  defp dispatch(_server, "plan.review.diff", params) do
    a = Map.get(params, "a", %{})
    b = Map.get(params, "b", %{})
    {:ok, Workshop.Plan.Review.diff(a, b)}
  end

  defp dispatch(_server, "autonomy.run", params) do
    queue = Map.get(params, "queue", [])
    ctx = Map.get(params, "ctx", %{})
    {:ok, Workshop.Autonomy.Runner.run(queue, ctx, [])}
  end

  defp dispatch(server, "inbox.wait_free", params) do
    # Non-blocking listing: returns immediately with current items.
    dispatch(server, "inbox.list", params)
  end

  defp dispatch(_server, method, _params) do
    {:error, "unknown_method", "unknown method: #{inspect(method)}"}
  end

  defp send_response(socket, id, {:ok, result}) do
    :gen_tcp.send(socket, Workshop.Protocol.encode_response(id, true, result) <> "\n")
  end

  defp send_response(socket, id, {:error, code, message}) do
    :gen_tcp.send(socket, Workshop.Protocol.encode_response(id, false, code) <> "\n")
    _ = message
    :ok
  end

  defp peer_check(socket_path) do
    case File.stat(socket_path) do
      {:ok, stat} ->
        current = current_uid()
        if current == nil or stat.uid == current, do: :ok, else: {:error, :peer_denied}

      {:error, _} ->
        :ok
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
end
