defmodule Workshop.Metrics.Projection do
  @moduledoc """
  Pure deterministic metric projection from events and spans.
  Computes metric records with source_digest for verification.
  """

  alias Workshop.Metrics.Dictionary

  @type event :: %{
          event_id: non_neg_integer(),
          stream_id: String.t(),
          version: non_neg_integer(),
          type: String.t(),
          payload: map(),
          trace_id: String.t() | nil,
          span_id: String.t() | nil,
          actor: String.t(),
          payload_hash: String.t(),
          created_at: String.t()
        }

  @type span :: %{
          name: String.t(),
          trace_id: String.t(),
          span_id: String.t(),
          parent_span_id: String.t() | nil,
          start_time_ns: non_neg_integer(),
          end_time_ns: non_neg_integer() | nil,
          attributes: map(),
          status: :ok | :error | :unset,
          links: [map()],
          _dropped_count: non_neg_integer()
        }

  @type metric_record :: %{
          name: String.t(),
          value: float() | :insufficient_data | String.t(),
          numerator: non_neg_integer() | float(),
          denominator: pos_integer() | float(),
          coverage: float(),
          source_digest: String.t(),
          window: %{start: String.t(), end: String.t()},
          definition_version: String.t()
        }

  @spec compute([event()], [span()], map()) :: [metric_record()]
  def compute(events, spans, opts \\ []) do
    # Normalize events to string keys for consistency (event log stores JSON with string keys)
    normalized_events =
      Enum.map(events, fn e ->
        Enum.into(e, %{}, fn {k, v} -> {to_string(k), v} end)
      end)

    window = Keyword.get(opts, :window, default_window(normalized_events))

    Dictionary.all()
    |> Enum.map(fn metric ->
      compute_metric(metric, normalized_events, spans, window)
    end)
  end

  @spec compute_metric(map(), [event()], [span()], map()) :: metric_record()
  defp compute_metric(metric, events, spans, window) do
    name = metric.name
    coverage_rule = metric.coverage_rule
    definition_version = metric.definition_version

    case name do
      "lost_ack_events" ->
        compute_lost_ack_events(events, coverage_rule, definition_version, window)

      "capability_receipt_coverage" ->
        compute_capability_receipt_coverage(events, coverage_rule, definition_version, window)

      "escalation_packet_completeness" ->
        compute_escalation_packet_completeness(events, coverage_rule, definition_version, window)

      "task_success_rate" ->
        compute_task_success_rate(events, coverage_rule, definition_version, window)

      "span_ok_rate" ->
        compute_span_ok_rate(spans, coverage_rule, definition_version, window)

      "trace_coverage" ->
        compute_trace_coverage(events, spans, coverage_rule, definition_version, window)

      "span_completeness" ->
        compute_span_completeness(spans, coverage_rule, definition_version, window)

      "time_to_first_signal_p95" ->
        compute_time_to_first_signal_p95(events, coverage_rule, definition_version, window)

      "verified_change_rate" ->
        compute_verified_change_rate(events, coverage_rule, definition_version, window)

      "code_mode_tokens_ratio" ->
        compute_code_mode_tokens_ratio(spans, coverage_rule, definition_version, window)

      _ ->
        %{
          "name" => name,
          "value" => :insufficient_data,
          "numerator" => 0,
          "denominator" => 0,
          "coverage" => 0.0,
          "source_digest" => source_digest(%{}, name),
          "window" => window,
          "definition_version" => definition_version
        }
    end
  end

  # --- Individual metric computations ---

  defp compute_lost_ack_events(events, coverage_rule, definition_version, window) do
    task_created =
      Enum.filter(events, fn e -> Map.get(e, "type") == "TaskCreated" end)

    acked_count = length(task_created)

    terminal_states = ["done", "failed", "closed"]

    terminal_events =
      Enum.filter(events, fn e ->
        Map.get(e, "type") == "TaskStateChanged" and
          Map.get(Map.get(e, "payload", %{}), "state") in terminal_states
      end)

    terminal_task_ids =
      Enum.map(terminal_events, &Map.get(Map.get(&1, "payload", %{}), "task_id"))
      |> Enum.uniq()

    acked_task_ids =
      Enum.map(task_created, &Map.get(Map.get(&1, "payload", %{}), "task_id"))

    lost_count =
      acked_task_ids
      |> Enum.reject(&(&1 in terminal_task_ids))
      |> length()

    coverage = if acked_count > 0, do: 1.0, else: 1.0

    value =
      if coverage >= coverage_rule do
        if acked_count > 0, do: lost_count / acked_count, else: 0.0
      else
        :insufficient_data
      end

    source_data = %{
      acked_count: acked_count,
      lost_count: lost_count,
      terminal_task_ids: terminal_task_ids
    }

    %{
      "name" => "lost_ack_events",
      "value" => value,
      "numerator" => lost_count,
      "denominator" => acked_count,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "lost_ack_events"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_capability_receipt_coverage(events, coverage_rule, definition_version, window) do
    capability_calls =
      Enum.filter(events, fn e ->
        Map.get(e, "stream_id") == "capability.calls" and
          Map.get(e, "type") == "capability.called"
      end)

    total = length(capability_calls)

    with_receipt =
      Enum.count(capability_calls, fn e ->
        receipt_hash = Map.get(Map.get(e, "payload", %{}), "receipt_hash")
        receipt_hash != nil and receipt_hash != ""
      end)

    coverage = if total > 0, do: 1.0, else: 1.0

    value =
      if coverage >= coverage_rule do
        if total > 0, do: with_receipt / total, else: 1.0
      else
        :insufficient_data
      end

    source_data = %{total: total, with_receipt: with_receipt}

    %{
      "name" => "capability_receipt_coverage",
      "value" => value,
      "numerator" => with_receipt,
      "denominator" => total,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "capability_receipt_coverage"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_escalation_packet_completeness(events, coverage_rule, definition_version, window) do
    opened_events =
      Enum.filter(events, fn e -> Map.get(e, "type") == "escalation.opened" end)

    total = length(opened_events)

    complete_count =
      Enum.count(opened_events, fn e ->
        packet = Map.get(Map.get(e, "payload", %{}), "packet")

        case packet do
          nil ->
            false

          _ ->
            required = [
              "question",
              "options",
              "recommendation",
              "summary",
              "spec_links",
              "task_links",
              "evidence_hashes",
              "diff_refs",
              "paths_tried",
              "risk",
              "rollback",
              "deadline"
            ]

            Enum.all?(required, fn field ->
              value = Map.get(packet, field)

              cond do
                is_nil(value) -> false
                is_binary(value) and value == "" -> false
                is_list(value) and value == [] and field != "diff_refs" -> false
                true -> true
              end
            end)
        end
      end)

    coverage = if total > 0, do: 1.0, else: 1.0

    value =
      if coverage >= coverage_rule do
        if total > 0, do: complete_count / total, else: 1.0
      else
        :insufficient_data
      end

    source_data = %{total: total, complete: complete_count}

    %{
      "name" => "escalation_packet_completeness",
      "value" => value,
      "numerator" => complete_count,
      "denominator" => total,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "escalation_packet_completeness"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_task_success_rate(events, coverage_rule, definition_version, window) do
    task_created =
      Enum.filter(events, fn e -> Map.get(e, "type") == "TaskCreated" end)

    terminal_events =
      Enum.filter(events, fn e ->
        Map.get(e, "type") == "TaskStateChanged" and
          Map.get(Map.get(e, "payload", %{}), "state") in ["done", "failed", "closed"]
      end)

    terminal_by_task =
      Enum.reduce(terminal_events, %{}, fn e, acc ->
        task_id = Map.get(Map.get(e, "payload", %{}), "task_id")
        state = Map.get(Map.get(e, "payload", %{}), "state")
        Map.put(acc, task_id, state)
      end)

    total_tasks = length(task_created)
    tasks_with_terminal = map_size(terminal_by_task)

    done_count =
      Enum.count(terminal_by_task, fn {_task_id, state} -> state == "done" end)

    coverage = if total_tasks > 0, do: tasks_with_terminal / total_tasks, else: 0.0

    value =
      if coverage >= coverage_rule do
        if tasks_with_terminal > 0, do: done_count / tasks_with_terminal, else: 0.0
      else
        :insufficient_data
      end

    source_data = %{
      total_tasks: total_tasks,
      tasks_with_terminal: tasks_with_terminal,
      done_count: done_count
    }

    %{
      "name" => "task_success_rate",
      "value" => value,
      "numerator" => done_count,
      "denominator" => tasks_with_terminal,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "task_success_rate"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_span_ok_rate(spans, coverage_rule, definition_version, window) do
    total_spans = length(spans)
    ok_spans = Enum.count(spans, &(&1["status"] == :ok))

    expected_span_names = [
      "workshop.intent",
      "workshop.task",
      "workshop.capability",
      "workshop.code_mode",
      "workshop.sandbox",
      "workshop.escalation",
      "workshop.dream",
      "agent.task",
      "llm.call",
      "tool.call",
      "hkit.verify",
      "resource.profile"
    ]

    expected_count =
      Enum.count(spans, fn s -> Map.get(s, "name") in expected_span_names end)

    coverage = if expected_count > 0, do: total_spans / expected_count, else: 1.0
    coverage = min(coverage, 1.0)

    value =
      if coverage >= coverage_rule do
        if expected_count > 0, do: ok_spans / expected_count, else: 0.0
      else
        :insufficient_data
      end

    source_data = %{
      total_spans: total_spans,
      ok_spans: ok_spans,
      expected_count: expected_count
    }

    %{
      "name" => "span_ok_rate",
      "value" => value,
      "numerator" => ok_spans,
      "denominator" => expected_count,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "span_ok_rate"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_trace_coverage(_events, spans, coverage_rule, definition_version, window) do
    task_spans = Enum.filter(spans, &(&1["name"] == "workshop.task"))
    total_runs = length(task_spans)

    runs_with_root =
      Enum.count(task_spans, fn s ->
        parent = Map.get(s, "parent_span_id")
        is_nil(parent) or parent == ""
      end)

    coverage = if total_runs > 0, do: 1.0, else: 1.0

    value =
      if coverage >= coverage_rule do
        if total_runs > 0, do: runs_with_root / total_runs, else: 0.0
      else
        :insufficient_data
      end

    source_data = %{total_runs: total_runs, runs_with_root: runs_with_root}

    %{
      "name" => "trace_coverage",
      "value" => value,
      "numerator" => runs_with_root,
      "denominator" => total_runs,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "trace_coverage"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_span_completeness(spans, coverage_rule, definition_version, window) do
    expected_names = [
      "workshop.intent",
      "workshop.task",
      "workshop.capability",
      "workshop.escalation",
      "agent.task",
      "hkit.verify"
    ]

    present_names =
      spans
      |> Enum.map(&Map.get(&1, "name"))
      |> Enum.uniq()

    expected_count = length(expected_names)
    present_count = Enum.count(expected_names, &(&1 in present_names))

    coverage = if expected_count > 0, do: 1.0, else: 1.0

    value =
      if coverage >= coverage_rule do
        if expected_count > 0, do: present_count / expected_count, else: 0.0
      else
        :insufficient_data
      end

    source_data = %{expected: expected_names, present: present_names}

    %{
      "name" => "span_completeness",
      "value" => value,
      "numerator" => present_count,
      "denominator" => expected_count,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "span_completeness"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_time_to_first_signal_p95(events, coverage_rule, definition_version, window) do
    edit_events =
      Enum.filter(events, fn e -> Map.get(e, "type") == "edit.applied" end)
      |> Enum.sort_by(&Map.get(&1, "created_at"))

    signal_events =
      Enum.filter(events, fn e -> Map.get(e, "type") == "signal.emitted" end)
      |> Enum.sort_by(&Map.get(&1, "created_at"))

    latencies =
      Enum.flat_map(edit_events, fn edit ->
        case DateTime.from_iso8601(Map.get(edit, "created_at")) do
          {:ok, edit_time, _} ->
            Enum.find_value(signal_events, fn signal ->
              case DateTime.from_iso8601(Map.get(signal, "created_at")) do
                {:ok, signal_time, _} ->
                  if DateTime.compare(signal_time, edit_time) != :lt do
                    {:ok, DateTime.diff(signal_time, edit_time, :millisecond)}
                  else
                    nil
                  end

                {:error, _} ->
                  nil
              end
            end)

          {:error, _} ->
            nil
        end
      end)

    count = length(latencies)

    coverage = if count > 0, do: min(count / 10.0, 1.0), else: 0.0

    value =
      if coverage >= coverage_rule and count > 0 do
        sorted = Enum.sort(latencies)
        index = round(count * 0.95) - 1
        index = max(0, min(index, count - 1))
        Enum.at(sorted, index)
      else
        :insufficient_data
      end

    source_data = %{latencies: latencies, count: count}

    %{
      "name" => "time_to_first_signal_p95",
      "value" => value,
      "numerator" => 0,
      "denominator" => 0,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "time_to_first_signal_p95"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_verified_change_rate(_events, _coverage_rule, definition_version, window) do
    coverage = 0.0
    value = :insufficient_data

    source_data = %{note: "requires git + receipts integration"}

    %{
      "name" => "verified_change_rate",
      "value" => value,
      "numerator" => 0,
      "denominator" => 0,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "verified_change_rate"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  defp compute_code_mode_tokens_ratio(spans, _coverage_rule, definition_version, window) do
    code_mode_spans = Enum.filter(spans, &(&1["name"] == "workshop.code_mode"))
    llm_spans = Enum.filter(spans, &(&1["name"] == "llm.call"))

    coverage = 0.0
    value = :insufficient_data

    source_data = %{code_mode_count: length(code_mode_spans), llm_count: length(llm_spans)}

    %{
      "name" => "code_mode_tokens_ratio",
      "value" => value,
      "numerator" => 0,
      "denominator" => 0,
      "coverage" => coverage,
      "source_digest" => source_digest(source_data, "code_mode_tokens_ratio"),
      "window" => window,
      "definition_version" => definition_version
    }
  end

  # --- Helpers ---

  @spec default_window([event()]) :: map()
  def default_window(events) do
    times =
      events
      |> Enum.map(&Map.get(&1, "created_at"))
      |> Enum.filter(&(&1 != nil))
      |> Enum.map(fn dt_str ->
        case DateTime.from_iso8601(dt_str) do
          {:ok, dt, _} -> dt
          {:error, _} -> DateTime.utc_now()
        end
      end)

    if times == [] do
      now = DateTime.utc_now()
      start = DateTime.add(now, -24 * 60 * 60, :second)
      %{"start" => DateTime.to_iso8601(start), "end" => DateTime.to_iso8601(now)}
    else
      min_t = Enum.min(times)
      max_t = Enum.max(times)
      %{"start" => DateTime.to_iso8601(min_t), "end" => DateTime.to_iso8601(max_t)}
    end
  end

  @spec source_digest(map(), String.t()) :: String.t()
  defp source_digest(data, metric_name) do
    json = JSON.encode!(data)
    input = metric_name <> "|" <> json

    :crypto.hash(:sha256, input)
    |> Base.encode16(case: :lower)
    |> String.slice(0, 16)
  end
end
