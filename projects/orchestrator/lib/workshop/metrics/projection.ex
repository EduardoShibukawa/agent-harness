defmodule Workshop.Metrics.Projection do
  @moduledoc "Pure deterministic metric projection from events and spans."
  alias Workshop.Metrics.Dictionary
  @type event :: map()
  @type span :: map()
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
  @spec compute([event()], [span()], keyword()) :: [metric_record()]
  def compute(events, spans, opts \\ []) do
    normalized = Enum.map(events, &normalize_keys/1)
    window = Keyword.get(opts, :window, default_window(normalized))
    Dictionary.all() |> Enum.map(fn m -> compute_metric(m, normalized, spans, window) end)
  end

  defp compute_metric(m, e, s, w) do
    rule = m.coverage_rule
    ver = m.definition_version

    {num, den, cov, val, src} =
      case m.name do
        "lost_ack_events" ->
          lost_ack(e)

        "capability_receipt_coverage" ->
          cap_receipt(e)

        "escalation_packet_completeness" ->
          esc_complete(e)

        "task_success_rate" ->
          task_success(e)

        "span_ok_rate" ->
          span_ok(s)

        "trace_coverage" ->
          trace_cov(e, s)

        "span_completeness" ->
          span_comp(s)

        "time_to_first_signal_p95" ->
          ttf_signal(e)

        "verified_change_rate" ->
          {0, 0, 0.0, :insufficient_data, %{"note" => "requires git+receipts"}}

        "code_mode_tokens_ratio" ->
          {0, 0, 0.0, :insufficient_data, %{"code_mode" => 0, "llm" => 0}}

        _ ->
          {0, 0, 0.0, :insufficient_data, %{}}
      end

    value = if cov >= rule, do: val, else: :insufficient_data

    %{
      "name" => m.name,
      "value" => value,
      "numerator" => num,
      "denominator" => den,
      "coverage" => cov,
      "source_digest" => digest(src, m.name),
      "window" => w,
      "definition_version" => ver
    }
  end

  # lost_ack_events: check version continuity per stream
  defp lost_ack(e) do
    events_list = if is_list(e), do: e, else: []
    streams = Enum.group_by(events_list, & &1["stream_id"])

    {total_lost, total_expected, stream_details} =
      Enum.reduce(streams, {0, 0, []}, fn {stream_id, events}, {lost_acc, exp_acc, details} ->
        sorted = Enum.sort_by(events, & &1["version"])
        versions = Enum.map(sorted, & &1["version"])
        max_v = Enum.max(versions)
        expected = max_v + 1
        dup_count = length(versions) - length(Enum.uniq(versions))
        unique_versions = length(Enum.uniq(versions))
        lost = expected - unique_versions + dup_count

        detail = %{
          "stream_id" => stream_id,
          "versions" => versions,
          "expected" => expected,
          "lost" => lost,
          "events" => sorted
        }

        {lost_acc + lost, exp_acc + expected, [detail | details]}
      end)

    cov = if total_expected > 0, do: 1.0, else: 0.0
    val = if total_expected > 0, do: total_lost / total_expected, else: 0.0

    {total_lost, total_expected, cov, val,
     %{
       "streams" => map_size(streams),
       "expected" => total_expected,
       "lost" => total_lost,
       "details" => Enum.reverse(stream_details)
     }}
  end

  defp cap_receipt(e) do
    c = fst(e, "capability.calls", "capability.called")
    a = length(c)
    r = Enum.count(c, &(&1["payload"]["receipt_hash"] != ""))
    cov = if a > 0, do: 1.0, else: 0.0
    val = if a > 0, do: r / a, else: 1.0
    {r, a, cov, val, %{"total" => a, "with_receipt" => r, "events" => c}}
  end

  defp esc_complete(e) do
    o = ft(e, "escalation.opened")
    a = length(o)

    req = [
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

    {comp, details} =
      Enum.reduce(o, {0, []}, fn x, {count, dets} ->
        p = x["payload"]["packet"] || %{}

        complete =
          Enum.all?(req, fn f ->
            v = Map.get(p, f)

            v != nil and not (is_binary(v) and v == "") and
              not (is_list(v) and v == [] and f != "diff_refs")
          end)

        new_count = if complete, do: count + 1, else: count
        detail = %{"event_id" => x["event_id"], "complete" => complete, "packet" => p}
        {new_count, [detail | dets]}
      end)

    cov = if a > 0, do: 1.0, else: 0.0
    val = if a > 0, do: comp / a, else: 1.0
    {comp, a, cov, val, %{"total" => a, "complete" => comp, "details" => Enum.reverse(details)}}
  end

  # task_success_rate: use real events - attempt.finished (result=success, error=failed), attempt.timed_out, task.closed
  defp task_success(e) do
    created = ft(e, "TaskCreated")
    total_tasks = length(created)

    # Collect all terminal events
    terminal_events =
      ft(e, "attempt.finished") ++ ft(e, "attempt.timed_out") ++ ft(e, "task.closed")

    {terminal, details} =
      Enum.reduce(terminal_events, {%{}, []}, fn ev, {acc, dets} ->
        # Extract task_id from stream_id (format: "task:<task_id>")
        task_id =
          case String.split(ev["stream_id"], ":") do
            ["task", id] -> id
            _ -> Map.get(ev["payload"], "task_id")
          end

        payload = ev["payload"]

        new_status =
          cond do
            task_id && is_map(payload) && Map.has_key?(payload, "result") -> "done"
            task_id && is_map(payload) && Map.has_key?(payload, "error") -> "failed"
            task_id && ev["type"] == "attempt.timed_out" -> "failed"
            task_id && ev["type"] == "task.closed" -> "closed"
            true -> nil
          end

        new_acc = if new_status, do: Map.put(acc, task_id, new_status), else: acc

        detail =
          if new_status,
            do: %{"task_id" => task_id, "status" => new_status, "event_id" => ev["event_id"]},
            else: nil

        {new_acc, [detail | dets]}
      end)

    tasks_with_terminal = map_size(terminal)
    done_count = Enum.count(terminal, fn {_, status} -> status == "done" end)

    cov = if total_tasks > 0, do: tasks_with_terminal / total_tasks, else: 0.0
    val = if tasks_with_terminal > 0, do: done_count / tasks_with_terminal, else: 0.0

    {done_count, tasks_with_terminal, cov, val,
     %{
       "total_tasks" => total_tasks,
       "with_terminal" => tasks_with_terminal,
       "done" => done_count,
       "details" => Enum.reject(details, &is_nil/1)
     }}
  end

  defp span_ok(s) do
    exp = [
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

    a = length(s)
    o = Enum.count(s, &(&1["status"] == :ok))
    ec = Enum.count(s, &(&1["name"] in exp))
    # Coverage = actual_spans / expected_spans (if expected > 0)
    cov = if ec > 0, do: min(a / ec, 1.0), else: 0.0
    val = if ec > 0, do: o / ec, else: 0.0
    {o, ec, cov, val, %{"total" => a, "ok" => o, "expected" => ec, "spans" => s}}
  end

  defp trace_cov(_e, s) do
    t = Enum.filter(s, &(&1["name"] == "workshop.task"))
    a = length(t)

    r =
      Enum.count(t, fn x ->
        p = x["parent_span_id"]
        is_nil(p) or p == ""
      end)

    cov = if a > 0, do: 1.0, else: 0.0
    val = if a > 0, do: r / a, else: 0.0
    {r, a, cov, val, %{"total" => a, "with_root" => r, "spans" => t}}
  end

  defp span_comp(s) do
    exp = [
      "workshop.intent",
      "workshop.task",
      "workshop.capability",
      "workshop.escalation",
      "agent.task",
      "hkit.verify"
    ]

    p = s |> Enum.map(& &1["name"]) |> Enum.uniq()
    ec = length(exp)
    pc = Enum.count(exp, &(&1 in p))
    # Coverage = 1.0 if we have spans to check, 0.0 if no spans at all
    cov = if length(s) > 0, do: 1.0, else: 0.0
    val = if ec > 0, do: pc / ec, else: 0.0
    {pc, ec, cov, val, %{"expected" => exp, "present" => p, "spans" => s}}
  end

  defp ttf_signal(e) do
    eds = ft(e, "edit.applied") |> Enum.sort_by(& &1["created_at"])
    sig = ft(e, "signal.emitted") |> Enum.sort_by(& &1["created_at"])

    lat =
      for x <- eds,
          y <- sig,
          {:ok, ex, _} <- [DateTime.from_iso8601(x["created_at"])],
          {:ok, sy, _} <- [DateTime.from_iso8601(y["created_at"])],
          DateTime.compare(sy, ex) != :lt,
          do: DateTime.diff(sy, ex, :millisecond)

    c = length(lat)
    cov = if c > 0, do: min(c / 10.0, 1.0), else: 0.0

    val =
      if cov >= 0.95 and c > 0 do
        Enum.at(Enum.sort(lat), max(0, min(round(c * 0.95) - 1, c - 1)))
      else
        :insufficient_data
      end

    {0, 0, cov, val, %{"latencies" => lat, "count" => c, "edits" => eds, "signals" => sig}}
  end

  defp ft(e, t), do: Enum.filter(e, &(&1["type"] == t))
  defp fst(e, st, t), do: Enum.filter(e, &(&1["stream_id"] == st and &1["type"] == t))
  defp normalize_keys(m) when is_map(m), do: Enum.into(m, %{}, fn {k, v} -> {to_string(k), v} end)
  defp normalize_keys(l) when is_list(l), do: Enum.map(l, &normalize_keys/1)
  defp normalize_keys(other), do: other

  def default_window(e) do
    times =
      e
      |> Enum.map(&Map.get(&1, "created_at"))
      |> Enum.filter(& &1)
      |> Enum.map(fn d ->
        case DateTime.from_iso8601(d) do
          {:ok, dt, _} -> dt
          _ -> DateTime.utc_now()
        end
      end)

    if times == [],
      do:
        (
          now = DateTime.utc_now()
          start = DateTime.add(now, -86400, :second)
          %{"start" => DateTime.to_iso8601(start), "end" => DateTime.to_iso8601(now)}
        ),
      else: %{
        "start" => DateTime.to_iso8601(Enum.min(times)),
        "end" => DateTime.to_iso8601(Enum.max(times))
      }
  end

  # source_digest: include the actual filtered events/spans used for computation
  defp digest(src, metric_name) do
    json = JSON.encode!(src)
    input = metric_name <> "|" <> json
    :crypto.hash(:sha256, input) |> Base.encode16(case: :lower) |> String.slice(0, 16)
  end
end
