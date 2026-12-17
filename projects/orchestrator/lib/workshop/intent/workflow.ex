defmodule Workshop.Intent.Workflow do
  @moduledoc "I/O edge: records intent/design/judge events to EventLog. JudgeGate stays pure."

  @dialyzer {:nowarn_function, [record_intent: 3, submit_design: 3, judge: 4, materialize: 3]}
  @dialyzer {:no_match, [record_intent: 3, submit_design: 3, judge: 4, materialize: 3]}

  alias Workshop.State.EventLog
  alias Workshop.Intent.IntentContract
  alias Workshop.Intent.DesignPacket
  alias Workshop.Intent.JudgeGate

  @spec record_intent(String.t(), map(), map(), atom()) :: {:ok, map()} | {:error, term}
  def record_intent(intent_id, contract_params, meta \\ %{}, event_log \\ EventLog) do
    stream_id = "intent:" <> intent_id

    contract =
      case IntentContract.new(contract_params) do
        {:ok, c} ->
          c

        {:error, :missing_fields, fields} ->
          raise("Invalid intent contract: missing #{inspect(fields)}")
      end

    # Append intent.contract event (always)
    case EventLog.append(stream_id, 0, "intent.contract", contract, meta, event_log) do
      {:ok, _} = ok ->
        # If understood, append intent.understood
        if IntentContract.understood?(contract) do
          case EventLog.append(
                 stream_id,
                 1,
                 "intent.understood",
                 %{intent_id: intent_id},
                 meta,
                 event_log
               ) do
            {:ok, _} -> ok
            {:error, e} -> {:error, e}
          end
        else
          ok
        end

      {:error, e} ->
        {:error, e}
    end
  end

  @spec submit_design(String.t(), map(), map(), atom()) ::
          {:ok, map()} | {:error, :intent_not_understood | term}
  def submit_design(intent_id, packet_params, meta \\ %{}, event_log \\ EventLog) do
    stream_id = "intent:" <> intent_id

    # Check if intent.understood exists in stream
    case EventLog.read_stream(stream_id, event_log) do
      {:ok, events} ->
        has_understood = Enum.any?(events, fn e -> e.type == "intent.understood" end)

        if not has_understood do
          {:error, :intent_not_understood}
        else
          # Validate and create design packet
          case DesignPacket.new(packet_params) do
            {:ok, packet} ->
              # Get current version (last event's version)
              version = (List.last(events) || %{version: 0}).version
              EventLog.append(stream_id, version, "design.submitted", packet, meta, event_log)

            {:error, :missing_fields, fields} ->
              {:error, {:missing_fields, fields}}

            {:error, :ac_validation_failed, errors} ->
              {:error, {:ac_validation_failed, errors}}
          end
        end

      {:error, e} ->
        {:error, e}
    end
  end

  @spec judge(String.t(), map(), [JudgeGate.vv()], map(), atom()) :: {:ok, map()} | {:error, term}
  def judge(intent_id, packet_params, verdicts, meta \\ %{}, event_log \\ EventLog) do
    stream_id = "intent:" <> intent_id

    case DesignPacket.new(packet_params) do
      {:ok, packet} ->
        # Get current version
        case EventLog.read_stream(stream_id, event_log) do
          {:ok, events} ->
            version = (List.last(events) || %{version: 0}).version
            decision = JudgeGate.decide(packet, verdicts, 0, meta[:human_approved] || false)

            # Always append judge.verdict
            verdict_event = %{
              intent_id: intent_id,
              decision: decision_to_map(decision),
              verdicts: verdicts
            }

            case EventLog.append(
                   stream_id,
                   version,
                   "judge.verdict",
                   verdict_event,
                   meta,
                   event_log
                 ) do
              {:ok, _} = ok ->
                if decision == :pass do
                  # Append judge.passed
                  next_ver = version + 1

                  case EventLog.append(
                         stream_id,
                         next_ver,
                         "judge.passed",
                         %{intent_id: intent_id},
                         meta,
                         event_log
                       ) do
                    {:ok, _} -> ok
                    {:error, reason} -> {:error, reason}
                  end
                else
                  ok
                end

              {:error, reason} ->
                {:error, reason}
            end

          {:error, :missing_fields, fields} ->
            {:error, {:missing_fields, fields}}

          {:error, :ac_validation_failed, errors} ->
            {:error, {:ac_validation_failed, errors}}
        end

      {:error, :missing_fields, fields} ->
        {:error, {:missing_fields, fields}}

      {:error, :ac_validation_failed, errors} ->
        {:error, {:ac_validation_failed, errors}}
    end
  end

  @spec materialize(String.t(), map(), map(), atom()) ::
          {:ok, [map()]} | {:error, :judge_not_passed | term}
  def materialize(intent_id, packet_params, meta \\ %{}, event_log \\ EventLog) do
    stream_id = "intent:" <> intent_id

    case DesignPacket.new(packet_params) do
      {:ok, packet} ->
        # Check for judge.passed
        case EventLog.read_stream(stream_id, event_log) do
          {:ok, events} ->
            has_passed = Enum.any?(events, fn e -> e.type == "judge.passed" end)

            if not has_passed do
              {:error, :judge_not_passed}
            else
              # Get current version
              version = (List.last(events) || %{version: 0}).version

              # Materialize tasks (always succeeds with :pass)
              {:ok, tasks} = JudgeGate.materialize_tasks(packet, :pass)
              # Append one task.materialized per task
              Enum.reduce_while(tasks, version, fn task, ver ->
                task_event = %{
                  task_id: task.id,
                  intent_id: intent_id,
                  acs: task.acs,
                  risk_class: task.risk_class,
                  depends: task.depends
                }

                case EventLog.append(
                       stream_id,
                       ver,
                       "task.materialized",
                       task_event,
                       meta,
                       event_log
                     ) do
                  {:ok, _} ->
                    {:cont, ver + 1}

                  {:error, reason} ->
                    {:halt, {:error, reason}}

                  other ->
                    {:halt, {:error, {:unexpected, other}}}
                end
              end)
              |> then(fn
                {:ok, tasks} -> {:ok, tasks}
                {:halt, {:error, reason}} -> {:error, reason}
                ver when is_integer(ver) -> {:ok, tasks}
              end)
            end

          {:error, :missing_fields, fields} ->
            {:error, {:missing_fields, fields}}

          {:error, :ac_validation_failed, errors} ->
            {:error, {:ac_validation_failed, errors}}
        end

      {:error, :missing_fields, fields} ->
        {:error, {:missing_fields, fields}}

      {:error, :ac_validation_failed, errors} ->
        {:error, {:ac_validation_failed, errors}}
    end
  end

  defp decision_to_map(:pass), do: %{status: "pass"}

  defp decision_to_map({:needs_changes, reasons}),
    do: %{status: "needs_changes", reasons: reasons}

  defp decision_to_map({:escalate, reason}), do: %{status: "escalate", reason: reason}
end
