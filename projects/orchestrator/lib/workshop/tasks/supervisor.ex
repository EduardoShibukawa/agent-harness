defmodule Workshop.Tasks.Supervisor do
  @moduledoc """
  DynamicSupervisor for task runners — one worker per task attempt.

  The supervisor starts a `Workshop.Tasks.Runner` task (not a GenServer) for each
  task attempt. The runner reads its task from the event log, runs the work
  function under a wall timeout, appends events, and holds no durable truth.
  Crash → supervisor restart reloads from events.

  Public API:
  - `start_task/4` — starts a new task attempt, returns {:ok, runner_ref} | {:error, reason}
  - `child_spec/1` — for inclusion in the application supervision tree
  """

  use DynamicSupervisor

  alias Workshop.State.EventLog
  alias Workshop.State.Projection
  alias Workshop.Tasks.Policy
  alias Workshop.Tasks.Runner
  alias Workshop.Escalation.Queue

  @spec start_link(keyword) :: Supervisor.on_start()
  def start_link(opts \\ []) do
    event_log_name = Keyword.get(opts, :event_log, Workshop.State.EventLog)
    name = Keyword.get(opts, :name, __MODULE__)

    DynamicSupervisor.start_link(__MODULE__, %{event_log_name: event_log_name}, name: name)
  end

  @impl true
  def init(%{event_log_name: _event_log_name}) do
    DynamicSupervisor.init(strategy: :one_for_one, name: __MODULE__)
  end

  @spec start_task(
          # task_id
          String.t(),
          # work function
          Runner.work_fun(),
          # meta: %{actor, trace_id, span_id, risk_class, approved_by, wall_elapsed_minutes}
          map(),
          # supervisor name
          atom() | pid()
        ) ::
          {:ok, Task.t()}
          | {:error, :escalated | :event_log_error | :projection_error | :no_supervisor}

  def start_task(task_id, work_fun, meta \\ %{}, supervisor \\ __MODULE__) do
    event_log_name = meta[:event_log] || Workshop.State.EventLog

    # 1. Check dispatch_allowed? before starting any attempt
    case EventLog.read_all(0, event_log_name) do
      {:ok, all_events} ->
        if not Queue.dispatch_allowed?(all_events) do
          {:error, :dispatch_paused}
        else
          # 2. Read current task view to check policy before starting
          case read_task_view(task_id, event_log_name) do
            {:ok, view} ->
              # Merge meta into view for policy checks
              view_with_meta = Map.merge(view, meta)

              # 3. Check policy — if escalation needed, don't start
              case Policy.next(view_with_meta, :failure) do
                :escalate ->
                  # Append escalation requested event
                  append_escalation_event(task_id, view_with_meta, meta)
                  {:error, :escalated}

                :failed ->
                  # cancelled or failed terminal state
                  {:error, :escalated}

                # :retry or :done (should not be :done here)
                _ ->
                  # 4. Start the runner as a supervised task
                  child_spec =
                    {Task,
                     fn ->
                       Runner.run(task_id, event_log_name, work_fun, meta)
                     end}

                  DynamicSupervisor.start_child(supervisor, child_spec)
              end

            {:error, :projection_error} ->
              {:error, :projection_error}
          end
        end

      {:error, _} ->
        {:error, :event_log_error}
    end
  end

  defp read_task_view(task_id, event_log_name) do
    case EventLog.read_stream("task:" <> task_id, event_log_name) do
      {:ok, events} ->
        {:ok, Projection.rebuild(events)}

      {:error, _} ->
        {:error, :projection_error}
    end
  end

  defp append_escalation_event(task_id, view, meta) do
    stream_id = "task:" <> task_id
    event_log_name = meta[:event_log] || Workshop.State.EventLog

    case EventLog.read_stream(stream_id, event_log_name) do
      {:ok, events} ->
        expected_version = length(events)

        EventLog.append(
          stream_id,
          expected_version,
          "task.escalation_requested",
          %{
            task_id: task_id,
            attempt: view.attempt,
            risk_class: Policy.risk_class(view),
            reason: "attempt_cap_exceeded",
            meta: meta
          },
          meta,
          event_log_name
        )

      {:error, _} ->
        # Best effort
        :ok
    end
  end
end
