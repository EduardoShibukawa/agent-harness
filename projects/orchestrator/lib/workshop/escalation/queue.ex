defmodule Workshop.Escalation.Queue do
  @moduledoc """
  Bounded escalation queue with open/answer events.

  Max 5 open escalations. When full, `dispatch_allowed?/0` is false (dispatch pauses,
  nothing dropped). Answer `resume` re-enters `running` with a new attempt; `close`
  moves the task to `closed`.

  Events:
  - `escalation.opened` — payload: %{packet, task_id, escalation_id}
  - `escalation.answered` — payload: %{escalation_id, answer: "resume" | "close", actor}

  The queue is pure — events are appended to the event log by the caller.
  """

  alias Workshop.State.EventLog
  alias Workshop.Escalation.Packet

  @max_open 5

  @type escalation_state :: :open | :answered_resume | :answered_close
  @type escalation_record :: %{
          escalation_id: String.t(),
          task_id: String.t(),
          packet: Packet.t(),
          state: escalation_state(),
          answered_at: String.t() | nil,
          answered_by: String.t() | nil
        }

  @spec count_open([map()]) :: non_neg_integer()
  def count_open(events) do
    opened =
      Enum.filter(events, fn e -> e.type == "escalation.opened" end)
      |> Enum.map(& &1.payload)

    answered_ids =
      Enum.filter(events, fn e -> e.type == "escalation.answered" end)
      |> Enum.map(&Map.get(&1.payload, "escalation_id"))
      |> MapSet.new()

    Enum.count(opened, fn p -> not MapSet.member?(answered_ids, Map.get(p, "escalation_id")) end)
  end

  @spec dispatch_allowed?([map()]) :: boolean()
  def dispatch_allowed?(events) do
    count_open(events) < @max_open
  end

  @spec open(
          # event_log_name
          atom() | pid(),
          # task_id
          String.t(),
          # packet
          Packet.t(),
          # meta: %{actor, trace_id, span_id}
          map()
        ) ::
          {:ok, String.t()} | {:error, :incomplete_packet | :event_log_error}

  def open(event_log_name, task_id, packet, meta \\ %{}) do
    # 1. Validate packet completeness (fail-closed)
    case Packet.completeness(packet) do
      {:error, :incomplete, _missing} ->
        {:error, :incomplete_packet}

      {:ok, :complete} ->
        # 2. Always append escalation.opened for complete packets
        # The bound only pauses DISPATCH (checked via dispatch_allowed?/1)
        escalation_id = generate_escalation_id()

        stream_id = "escalation:" <> escalation_id

        payload = %{
          escalation_id: escalation_id,
          task_id: task_id,
          packet: struct_to_map(packet)
        }

        case EventLog.append(
               stream_id,
               0,
               "escalation.opened",
               payload,
               meta,
               event_log_name
             ) do
          {:ok, _event} ->
            {:ok, escalation_id}

          {:error, :version_conflict} ->
            # Should not happen on new stream, but handle anyway
            {:error, :event_log_error}

          {:error, reason} ->
            {:error, reason}
        end
    end
  end

  @spec answer(
          # event_log_name
          atom() | pid(),
          # escalation_id
          String.t(),
          # answer: "resume" | "close"
          String.t(),
          # meta: %{actor, trace_id, span_id}
          map()
        ) ::
          {:ok, :resume | :close}
          | {:error, :not_found | :already_answered | :invalid_answer | :event_log_error}

  @spec answer(
          # event_log_name
          atom() | pid(),
          # escalation_id
          String.t(),
          # answer: "resume" | "close"
          String.t(),
          # meta: %{actor, trace_id, span_id}
          map()
        ) ::
          {:ok, :resume | :close}
          | {:error,
             :not_found | :already_answered | :invalid_answer | :actor_required | :event_log_error}

  def answer(event_log_name, escalation_id, answer, meta \\ %{}) do
    if answer not in ["resume", "close"] do
      {:error, :invalid_answer}
    else
      actor = Map.get(meta, :actor)

      if is_nil(actor) do
        {:error, :actor_required}
      else
        stream_id = "escalation:" <> escalation_id

        case EventLog.read_stream(stream_id, event_log_name) do
          {:ok, events} ->
            # Check if already answered
            already_answered =
              Enum.any?(events, fn e -> e.type == "escalation.answered" end)

            if already_answered do
              {:error, :already_answered}
            else
              # Check escalation exists and get task_id
              opened_event = Enum.find(events, fn e -> e.type == "escalation.opened" end)

              if is_nil(opened_event) do
                {:error, :not_found}
              else
                task_id = Map.get(opened_event.payload, "task_id")
                # Append answered event
                expected_version = length(events)

                payload = %{
                  escalation_id: escalation_id,
                  task_id: task_id,
                  answer: answer,
                  actor: actor
                }

                case EventLog.append(
                       stream_id,
                       expected_version,
                       "escalation.answered",
                       payload,
                       meta,
                       event_log_name
                     ) do
                  {:ok, _} ->
                    # Also append to task stream
                    task_stream_id = "task:" <> task_id

                    case EventLog.read_stream(task_stream_id, event_log_name) do
                      {:ok, task_events} ->
                        task_expected_version = length(task_events)

                        task_event_type =
                          if answer == "resume", do: "task.resumed", else: "task.closed"

                        task_payload = %{
                          task_id: task_id,
                          actor: actor,
                          escalation_id: escalation_id
                        }

                        EventLog.append(
                          task_stream_id,
                          task_expected_version,
                          task_event_type,
                          task_payload,
                          meta,
                          event_log_name
                        )

                      {:error, _} ->
                        # Best effort
                        :ok
                    end

                    {:ok, if(answer == "resume", do: :resume, else: :close)}

                  {:error, :version_conflict} ->
                    {:error, :event_log_error}

                  {:error, reason} ->
                    {:error, reason}
                end
              end
            end

          {:error, _} ->
            {:error, :event_log_error}
        end
      end
    end
  end

  @spec get_open_escalations([map()]) :: [escalation_record()]
  def get_open_escalations(events) do
    opened_events =
      Enum.filter(events, fn e -> e.type == "escalation.opened" end)

    answered_ids =
      Enum.filter(events, fn e -> e.type == "escalation.answered" end)
      |> Enum.map(&Map.get(&1.payload, "escalation_id"))
      |> MapSet.new()

    Enum.flat_map(opened_events, fn e ->
      escalation_id = Map.get(e.payload, "escalation_id")

      if MapSet.member?(answered_ids, escalation_id) do
        []
      else
        [
          %{
            escalation_id: escalation_id,
            task_id: Map.get(e.payload, "task_id"),
            packet: Map.get(e.payload, "packet"),
            state: :open,
            answered_at: nil,
            answered_by: nil
          }
        ]
      end
    end)
  end

  @spec get_escalation_state(String.t(), [map()]) ::
          {:ok, escalation_state()} | {:error, :not_found}
  def get_escalation_state(escalation_id, events) do
    stream_events =
      Enum.filter(events, fn e ->
        e.stream_id == "escalation:" <> escalation_id
      end)

    if stream_events == [] do
      {:error, :not_found}
    else
      answered_event = Enum.find(stream_events, fn e -> e.type == "escalation.answered" end)

      case answered_event do
        nil ->
          {:ok, :open}

        event ->
          answer = Map.get(event.payload, "answer")

          case answer do
            "resume" -> {:ok, :answered_resume}
            "close" -> {:ok, :answered_close}
            # Should not happen, but handle gracefully
            _ -> {:ok, :open}
          end
      end
    end
  end

  defp generate_escalation_id do
    ("esc_" <> :crypto.strong_rand_bytes(16)) |> Base.encode16(case: :lower)
  end

  defp struct_to_map(struct) do
    struct
    |> Map.from_struct()
    |> convert_tuples_to_lists()
  end

  defp convert_tuples_to_lists(map) do
    Enum.into(map, %{}, fn {k, v} ->
      {k, convert_value(v)}
    end)
  end

  defp convert_value(value) when is_list(value) do
    Enum.map(value, &convert_value/1)
  end

  defp convert_value(value) when is_map(value) do
    convert_tuples_to_lists(value)
  end

  defp convert_value({a, b}) do
    [a, b]
  end

  defp convert_value(value) do
    value
  end
end
