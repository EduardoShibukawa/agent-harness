defmodule Workshop.Orchestrator do
  @moduledoc "Task orchestrator with inbox notifications and resume support.\n\nDesign gate (designgate) is owned by the harness; this module only dispatches.\nIntent contract (intent_contract) flows through specs and ADRs.\n"

  use GenServer

  alias Workshop.State.EventLog
  alias Workshop.Agent
  alias Workshop.Agent.External, as: ExternalAgent

  def start_link(opts \\ []) do
    name = Keyword.get(opts, :name, __MODULE__)
    GenServer.start_link(__MODULE__, opts, name: name)
  end

  def submit(spec, server \\ __MODULE__) do
    GenServer.call(server, {:submit, spec})
  end

  def status(task_id, server \\ __MODULE__) do
    GenServer.call(server, {:status, task_id})
  end

  def inbox(cursor \\ 0, server \\ __MODULE__) do
    GenServer.call(server, {:inbox, cursor})
  end

  def inbox_task(task_id, cursor \\ 0, server \\ __MODULE__) do
    GenServer.call(server, {:inbox_task, task_id, cursor})
  end

  def wait_task(task_id, cursor \\ 0, timeout \\ 30_000, server \\ __MODULE__) do
    deadline = System.monotonic_time(:millisecond) + timeout
    do_wait_task(task_id, cursor, deadline, server)
  end

  def resume(server \\ __MODULE__) do
    GenServer.call(server, :resume)
  end

  @impl true
  def init(opts) do
    event_log = Keyword.get(opts, :event_log, EventLog)
    {:ok, sup} = Task.Supervisor.start_link(name: Workshop.Orchestrator.TaskSupervisor)

    state = %{
      tasks: %{},
      event_log: event_log,
      supervisor: sup,
      waiters: []
    }

    {:ok, state, {:continue, :resume}}
  end

  @impl true
  def handle_continue(:resume, state) do
    state = do_resume(state)
    {:noreply, state}
  end

  @impl true
  def handle_call({:submit, spec}, _from, state) do
    task_id = "task_" <> Base.encode16(:crypto.strong_rand_bytes(4), case: :lower)
    workdir = Map.get(spec, :workdir) || Path.join(System.tmp_dir!(), task_id)
    File.mkdir_p!(workdir)

    if spec[:starter_path] && File.exists?(spec[:starter_path]) do
      File.cp_r!(spec[:starter_path], workdir)
    end

    if spec[:prompt] do
      File.write!(Path.join(workdir, "PROMPT.md"), spec[:prompt])
    end

    full_spec = Map.put(spec, :workdir, workdir) |> Map.put(:task_id, task_id)

    log_event(state.event_log, "orchestrator.tasks", "task.submitted", %{
      task_id: task_id,
      spec: full_spec
    })

    {_task, state} = spawn_agent(task_id, full_spec, state)

    {:reply, task_id, state}
  end

  @impl true
  def handle_call({:status, task_id}, _from, state) do
    case Map.get(state.tasks, task_id) do
      nil -> {:reply, {:error, :not_found}, state}
      t -> {:reply, {:ok, Map.take(t, [:status, :result, :attempt])}, state}
    end
  end

  @impl true
  def handle_call({:inbox_task, task_id, cursor}, _from, state) do
    msgs = read_inbox(state.event_log, cursor)
    filtered = Enum.filter(msgs, fn msg -> msg["task_id"] == task_id end)
    {:reply, filtered, state}
  end

  @impl true
  def handle_call({:inbox, cursor}, _from, state) do
    msgs = read_inbox(state.event_log, cursor)
    {:reply, msgs, state}
  end

  @impl true
  def handle_call({:wait, cursor, timeout}, from, state) do
    msgs = read_inbox(state.event_log, cursor)

    if msgs != [] do
      {:reply, msgs, state}
    else
      timer = Process.send_after(self(), {:wait_timeout, from}, timeout)
      waiters = [{from, cursor, timer} | state.waiters]
      {:noreply, %{state | waiters: waiters}}
    end
  end

  @impl true
  def handle_call(:resume, _from, state) do
    {:reply, :ok, do_resume(state)}
  end

  @impl true
  def handle_info({ref, result}, state) when is_reference(ref) do
    case find_task_by_ref(state.tasks, ref) do
      {task_id, task} ->
        status = if match?({:ok, _}, result), do: :completed, else: :failed
        updated_task = %{task | status: status, result: result}
        tasks = Map.put(state.tasks, task_id, updated_task)

        event_type = if status == :completed, do: "task.completed", else: "task.failed"

        log_event(state.event_log, "orchestrator.tasks", event_type, %{
          task_id: task_id,
          status: status,
          result: inspect(result)
        })

        publish_inbox(state.event_log, %{
          task_id: task_id,
          status: status,
          result: inspect(result)
        })

        state = %{state | tasks: tasks}
        state = notify_waiters(state)
        {:noreply, state}

      nil ->
        {:noreply, state}
    end
  end

  @impl true
  def handle_info({:DOWN, ref, :process, _pid, _reason}, state) do
    case find_task_by_ref(state.tasks, ref) do
      {task_id, task} ->
        if task.status == :running do
          updated_task = %{task | status: :failed, result: {:error, :crashed}}
          tasks = Map.put(state.tasks, task_id, updated_task)

          log_event(state.event_log, "orchestrator.tasks", "task.failed", %{
            task_id: task_id,
            result: {:error, :crashed}
          })

          publish_inbox(state.event_log, %{
            task_id: task_id,
            status: :failed,
            result: {:error, :crashed}
          })

          state = %{state | tasks: tasks}
          state = notify_waiters(state)
          {:noreply, state}
        else
          {:noreply, state}
        end

      nil ->
        {:noreply, state}
    end
  end

  @impl true
  def handle_info({:wait_timeout, from}, state) do
    waiters = Enum.reject(state.waiters, fn {f, _, _} -> f == from end)
    GenServer.reply(from, [])
    {:noreply, %{state | waiters: waiters}}
  end

  defp spawn_agent(task_id, spec, state) do
    workdir = get(spec, :workdir) || Path.join(System.tmp_dir!(), task_id)
    prompt = get(spec, :prompt)
    model = get(spec, :model) || "openai/gpt-4o-mini"

    File.mkdir_p!(workdir)

    external? = get(spec, :agent) == :external

    task =
      Task.Supervisor.async_nolink(state.supervisor, fn ->
        if external? do
          ExternalAgent.run(workdir,
            command: get(spec, :command) || "pi",
            args: get(spec, :args) || [],
            timeout_ms: get(spec, :timeout_ms),
            task_id: task_id,
            event_log: state.event_log
          )
        else
          Agent.run(workdir, prompt: prompt, model: model, event_log: state.event_log)
        end
      end)

    updated_task = %{
      task_id: task_id,
      spec: spec,
      status: :running,
      workdir: workdir,
      ref: task.ref,
      attempt: 1,
      result: nil
    }

    tasks = Map.put(state.tasks, task_id, updated_task)
    {task_id, %{state | tasks: tasks}}
  end

  defp do_wait_task(task_id, cursor, deadline, server) do
    case inbox_task(task_id, cursor, server) do
      [] ->
        if System.monotonic_time(:millisecond) >= deadline do
          []
        else
          Process.sleep(100)
          do_wait_task(task_id, cursor, deadline, server)
        end

      msgs ->
        msgs
    end
  end

  defp find_task_by_ref(tasks, ref) do
    Enum.find_value(tasks, fn {id, t} ->
      if t.ref == ref, do: {id, t}
    end)
  end

  defp do_resume(state) do
    case EventLog.read_stream("orchestrator.tasks", state.event_log) do
      {:ok, events} ->
        # Group by task_id
        submitted =
          events
          |> Enum.filter(&(&1.type == "task.submitted"))
          |> Enum.map(& &1.payload)

        completed_ids =
          events
          |> Enum.filter(&(&1.type in ["task.completed", "task.failed"]))
          |> Enum.map(& &1.payload["task_id"])
          |> MapSet.new()

        pending = Enum.reject(submitted, fn p -> MapSet.member?(completed_ids, p["task_id"]) end)

        state =
          Enum.reduce(pending, state, fn payload, acc ->
            spec = payload["spec"]
            task_id = payload["task_id"]
            {_, new_state} = spawn_agent(task_id, spec, acc)
            new_state
          end)

        state

      {:error, _} ->
        state
    end
  end

  defp read_inbox(event_log, cursor) do
    case EventLog.read_stream("orchestrator.inbox", event_log) do
      {:ok, events} ->
        events
        |> Enum.filter(&(&1.event_id > cursor))
        |> Enum.map(& &1.payload)

      {:error, _} ->
        []
    end
  end

  @doc false
  def publish_inbox(event_log, msg) do
    EventLog.append_next("orchestrator.inbox", "inbox.message", msg, %{}, event_log)
  end

  defp notify_waiters(state) do
    {remaining, _} =
      Enum.reduce(state.waiters, {[], false}, fn {from, cursor, timer}, {acc, _} ->
        msgs = read_inbox(state.event_log, cursor)

        if msgs != [] do
          Process.cancel_timer(timer)
          GenServer.reply(from, msgs)
          {acc, true}
        else
          {acc ++ [{from, cursor, timer}], true}
        end
      end)

    %{state | waiters: remaining}
  end

  defp get(map, key) when is_map(map) do
    Map.get(map, key) || Map.get(map, Atom.to_string(key))
  end

  defp log_event(event_log, stream, type, payload) do
    case EventLog.read_stream(stream, event_log) do
      {:ok, events} ->
        EventLog.append(stream, length(events), type, payload, %{}, event_log)

      {:error, _} ->
        EventLog.append(stream, 0, type, payload, %{}, event_log)
    end
  end
end
