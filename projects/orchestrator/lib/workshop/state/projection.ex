defmodule Workshop.State.Projection do
  @moduledoc """
  Pure event folding into a task view.
  The view is derived state, never a source of truth.
  """

  @type task_view :: %{
          task_id: String.t(),
          state: String.t(),
          attempt: non_neg_integer(),
          last_event_id: non_neg_integer(),
          projection_version: pos_integer()
        }

  @type event :: %{
          event_id: pos_integer(),
          stream_id: String.t(),
          version: pos_integer(),
          type: String.t(),
          payload: map(),
          trace_id: String.t() | nil,
          span_id: String.t() | nil,
          actor: String.t(),
          payload_hash: String.t(),
          created_at: String.t()
        }

  @spec init(String.t()) :: task_view()
  def init(task_id) do
    %{
      task_id: task_id,
      state: "task_ready",
      attempt: 0,
      last_event_id: 0,
      projection_version: 1
    }
  end

  @spec apply_event(task_view(), event()) :: task_view()
  def apply_event(view, event) do
    # Only process events for this task's stream
    if event.stream_id != "task:" <> view.task_id do
      view
    else
      new_view =
        case event.type do
          "TaskStateChanged" ->
            apply_state_change(view, event)

          "TaskAttemptIncremented" ->
            apply_attempt_increment(view, event)

          _ ->
            view
        end

      # Always update last_event_id and increment projection_version on relevant events
      if new_view != view do
        %{
          new_view
          | last_event_id: event.event_id,
            projection_version: view.projection_version + 1
        }
      else
        %{new_view | last_event_id: event.event_id}
      end
    end
  end

  @spec rebuild([event()]) :: task_view()
  def rebuild(events) do
    # Find the task_id from the first TaskCreated event, or use a default
    task_id =
      case Enum.find(events, fn e -> e.type == "TaskCreated" end) do
        nil -> "unknown"
        event -> Map.get(event.payload, "task_id", "unknown")
      end

    Enum.reduce(events, init(task_id), &apply_event(&2, &1))
  end

  defp apply_state_change(view, event) do
    new_state = Map.get(event.payload, "state", view.state)
    %{view | state: new_state}
  end

  defp apply_attempt_increment(view, event) do
    increment = Map.get(event.payload, "increment", 1)
    %{view | attempt: view.attempt + increment}
  end
end
