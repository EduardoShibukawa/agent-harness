defmodule Workshop.Tasks.Runner do
  @moduledoc """
  Task runner — executes one task attempt under a wall-clock timeout.

  Responsibilities:
  - Reads the current task view from the event log (via Projection)
  - Runs the provided work function with a timeout
  - Appends attempt.started / attempt.finished / attempt.timed_out events
  - Appends escalation events when policy decides to escalate
  - Holds NO durable truth — crash → Supervisor restart reloads from events

  The work function receives the task_view and must return {:ok, result} | {:error, reason}.
  """

  alias Workshop.State.EventLog
  alias Workshop.State.Projection
  alias Workshop.Tasks.Policy

  @type task_view :: Projection.task_view()
  @type work_fun :: (task_view() -> {:ok, term} | {:error, term})

  @spec run(
          # task_id
          String.t(),
          # event_log_name
          atom() | pid(),
          # work function
          work_fun(),
          # meta: %{actor, trace_id, span_id, test_timeout_ms}
          map()
        ) ::
          {:ok, term} | {:error, :timeout | :work_failed | :event_log_error | :projection_error}

  def run(task_id, event_log_name, work_fun, meta \\ %{}) do
    # 1. Read current task view from event log
    case read_task_view(task_id, event_log_name) do
      {:ok, view} ->
        # 2. Determine timeout from risk class (test override for failure injection)
        timeout_ms = Map.get(meta, :test_timeout_ms, Policy.timeout_ms(Policy.risk_class(view)))

        # 3. Append attempt.started and TaskAttemptIncremented events
        case append_attempt_started(event_log_name, task_id, view.attempt + 1, meta) do
          {:ok, _} ->
            # 4. Run work function under timeout
            run_with_timeout(work_fun, view, timeout_ms, event_log_name, task_id, meta)

          {:error, reason} ->
            {:error, reason}
        end

      {:error, :projection_error} ->
        {:error, :projection_error}
    end
  end

  defp read_task_view(task_id, event_log_name) do
    case EventLog.read_stream("task:" <> task_id, event_log_name) do
      {:ok, events} ->
        {:ok, Projection.rebuild(events)}

      {:error, _reason} ->
        {:error, :projection_error}
    end
  end

  defp run_with_timeout(work_fun, view, timeout_ms, event_log_name, task_id, meta) do
    # Trap exits to prevent crash propagation to caller
    Process.flag(:trap_exit, true)

    # Spawn a task to run the work function
    task_ref =
      Task.async(fn ->
        work_fun.(view)
      end)

    # Wait with timeout using yield (does not raise on timeout or crash)
    result =
      case Task.yield(task_ref, timeout_ms) do
        {:ok, {:ok, result}} ->
          # Work succeeded
          {:ok, result}

        {:ok, {:error, reason}} ->
          # Work returned error
          {:error, {:work_error, reason}}

        nil ->
          # Work timed out — kill the task
          Task.shutdown(task_ref, :brutal_kill)
          {:error, :timeout}

        {:exit, reason} ->
          # Work crashed/failed
          {:error, {:exit, reason}}
      end

    # Untrap exits
    Process.flag(:trap_exit, false)

    # Handle result and append appropriate event
    case result do
      {:ok, result} ->
        case append_attempt_finished(event_log_name, task_id, view.attempt + 1, result, nil, meta) do
          {:ok, _} -> {:ok, result}
          {:error, reason} -> {:error, reason}
        end

      {:error, :timeout} ->
        case append_attempt_timed_out(event_log_name, task_id, view.attempt + 1, meta) do
          {:ok, _} ->
            handle_escalation(event_log_name, task_id, view, :timeout, meta)
            {:error, :timeout}

          {:error, reason} ->
            {:error, reason}
        end

      {:error, {:work_error, reason}} ->
        case append_attempt_finished(event_log_name, task_id, view.attempt + 1, nil, reason, meta) do
          {:ok, _} ->
            handle_escalation(event_log_name, task_id, view, :failure, meta)
            {:error, :work_failed}

          {:error, reason} ->
            {:error, reason}
        end

      {:error, {:exit, reason}} ->
        case append_attempt_finished(event_log_name, task_id, view.attempt + 1, nil, reason, meta) do
          {:ok, _} ->
            handle_escalation(event_log_name, task_id, view, :failure, meta)
            {:error, :work_failed}

          {:error, reason} ->
            {:error, reason}
        end
    end
  end

  defp append_attempt_started(event_log_name, task_id, attempt, meta) do
    stream_id = "task:" <> task_id

    case EventLog.read_stream(stream_id, event_log_name) do
      {:ok, events} ->
        expected_version = length(events)
        # Append attempt.started
        case EventLog.append(
               stream_id,
               expected_version,
               "attempt.started",
               %{attempt: attempt},
               meta,
               event_log_name
             ) do
          {:ok, _} ->
            # Append TaskAttemptIncremented for projection
            new_version = expected_version + 1

            EventLog.append(
              stream_id,
              new_version,
              "TaskAttemptIncremented",
              %{increment: 1},
              meta,
              event_log_name
            )

          {:error, reason} ->
            {:error, reason}
        end

      {:error, _} ->
        {:error, :event_log_error}
    end
  end

  defp append_attempt_finished(event_log_name, task_id, attempt, result, error_reason, meta) do
    stream_id = "task:" <> task_id

    case EventLog.read_stream(stream_id, event_log_name) do
      {:ok, events} ->
        expected_version = length(events)
        payload = %{attempt: attempt}
        payload = if result != nil, do: Map.put(payload, :result, result), else: payload

        payload =
          if error_reason != nil,
            do: Map.put(payload, :error, inspect(error_reason)),
            else: payload

        EventLog.append(
          stream_id,
          expected_version,
          "attempt.finished",
          payload,
          meta,
          event_log_name
        )

      {:error, _} ->
        {:error, :event_log_error}
    end
  end

  defp append_attempt_timed_out(event_log_name, task_id, attempt, meta) do
    stream_id = "task:" <> task_id

    case EventLog.read_stream(stream_id, event_log_name) do
      {:ok, events} ->
        expected_version = length(events)

        EventLog.append(
          stream_id,
          expected_version,
          "attempt.timed_out",
          %{attempt: attempt},
          meta,
          event_log_name
        )

      {:error, _} ->
        {:error, :event_log_error}
    end
  end

  defp handle_escalation(event_log_name, task_id, view, outcome, meta) do
    # Check policy — if escalate, append task.escalation_requested event
    case Policy.next(view, outcome) do
      :escalate ->
        append_escalation_requested(event_log_name, task_id, view, outcome, meta)

      _ ->
        :ok
    end
  end

  defp append_escalation_requested(event_log_name, task_id, view, reason, meta) do
    stream_id = "task:" <> task_id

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
            reason: to_string(reason),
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
