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

  defp lost_ack(e) do
    c = ft(e, "TaskCreated")

    t =
      ft(e, "TaskStateChanged")
      |> Enum.filter(&(Map.get(&1["payload"] || %{}, "state") in ["done", "failed", "closed"]))

    a = length(c)

    l =
      a -
        length(
          Enum.filter(c, fn x ->
            x["payload"]["task_id"] in Enum.map(t, & &1["payload"]["task_id"])
          end)
        )

    cov = if a > 0, do: 1.0, else: 1.0
    val = if a > 0, do: l / a, else: 0.0
    {l, a, cov, val, %{"acked" => a, "lost" => l}}
  end

  defp cap_receipt(e) do
    c = fst(e, "capability.calls", "capability.called")
    a = length(c)
    r = Enum.count(c, &(&1["payload"]["receipt_hash"] != ""))
    cov = if a > 0, do: 1.0, else: 1.0
    val = if a > 0, do: r / a, else: 1.0
    {r, a, cov, val, %{"total" => a, "with_receipt" => r}}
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

    comp =
      Enum.count(o, fn x ->
        p = x["payload"]["packet"] || %{}

        Enum.all?(req, fn f ->
          v = Map.get(p, f)

          v != nil and not (is_binary(v) and v == "") and
            not (is_list(v) and v == [] and f != "diff_refs")
        end)
      end)

    cov = if a > 0, do: 1.0, else: 1.0
    val = if a > 0, do: comp / a, else: 1.0
    {comp, a, cov, val, %{"total" => a, "complete" => comp}}
  end

  defp task_success(e) do
    c = ft(e, "TaskCreated")

    t =
      ft(e, "TaskStateChanged")
      |> Enum.filter(&(Map.get(&1["payload"] || %{}, "state") in ["done", "failed", "closed"]))

    b =
      Enum.reduce(t, %{}, fn x, a ->
        Map.put(a, x["payload"]["task_id"], x["payload"]["state"])
      end)

    a = length(c)
    w = map_size(b)
    d = Enum.count(b, fn {_, s} -> s == "done" end)
    cov = if a > 0, do: w / a, else: 0.0
    val = if w > 0, do: d / w, else: 0.0
    {d, w, cov, val, %{"total" => a, "with_terminal" => w, "done" => d}}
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
    cov = if ec > 0, do: min(a / ec, 1.0), else: 1.0
    val = if ec > 0, do: o / ec, else: 0.0
    {o, ec, cov, val, %{"total" => a, "ok" => o, "expected" => ec}}
  end

  defp trace_cov(_e, s) do
    t = Enum.filter(s, &(&1["name"] == "workshop.task"))
    a = length(t)

    r =
      Enum.count(t, fn x ->
        p = x["parent_span_id"]
        is_nil(p) or p == ""
      end)

    cov = if a > 0, do: 1.0, else: 1.0
    val = if a > 0, do: r / a, else: 0.0
    {r, a, cov, val, %{"total" => a, "with_root" => r}}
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
    cov = 1.0
    val = if ec > 0, do: pc / ec, else: 0.0
    {pc, ec, cov, val, %{"expected" => exp, "present" => p}}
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

    {0, 0, cov, val, %{"latencies" => lat, "count" => c}}
  end

  defp ft(e, t), do: Enum.filter(e, &(&1["type"] == t))
  defp fst(e, st, t), do: Enum.filter(e, &(&1["stream_id"] == st and &1["type"] == t))
  defp normalize_keys(m), do: Enum.into(m, %{}, fn {k, v} -> {to_string(k), v} end)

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

  defp digest(d, n) do
    json = JSON.encode!(d)
    input = n <> "|" <> json
    :crypto.hash(:sha256, input) |> Base.encode16(case: :lower) |> String.slice(0, 16)
  end
end
