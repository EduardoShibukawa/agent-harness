defmodule Workshop.Metrics.ProjectionTest do
  use ExUnit.Case
  alias Workshop.Metrics.{Projection, Dictionary}

  setup do
    task = "t1"

    events = [
      %{
        "event_id" => 0,
        "stream_id" => "task:#{task}",
        "version" => 0,
        "type" => "TaskCreated",
        "payload" => %{"task_id" => task},
        "trace_id" => "tr",
        "span_id" => "s1",
        "actor" => "sys",
        "payload_hash" => "h0",
        "created_at" => "2024-01-01T00:00:00Z"
      },
      %{
        "event_id" => 1,
        "stream_id" => "task:#{task}",
        "version" => 1,
        "type" => "TaskStateChanged",
        "payload" => %{"state" => "done"},
        "trace_id" => "tr",
        "span_id" => "s2",
        "actor" => "sys",
        "payload_hash" => "h1",
        "created_at" => "2024-01-01T00:01:00Z"
      },
      %{
        "event_id" => 2,
        "stream_id" => "capability.calls",
        "version" => 0,
        "type" => "capability.called",
        "payload" => %{"receipt_hash" => "r1", "actor" => "w"},
        "trace_id" => "tr",
        "span_id" => "s3",
        "actor" => "w",
        "payload_hash" => "h2",
        "created_at" => "2024-01-01T00:02:00Z"
      },
      %{
        "event_id" => 3,
        "stream_id" => "capability.calls",
        "version" => 1,
        "type" => "capability.called",
        "payload" => %{"receipt_hash" => "", "actor" => "w"},
        "trace_id" => "tr",
        "span_id" => "s4",
        "actor" => "w",
        "payload_hash" => "h3",
        "created_at" => "2024-01-01T00:03:00Z"
      },
      %{
        "event_id" => 4,
        "stream_id" => "escalation:esc1",
        "version" => 0,
        "type" => "escalation.opened",
        "payload" => %{
          "packet" => %{
            "question" => "Q",
            "options" => ["a", "b"],
            "recommendation" => "a",
            "summary" => "s",
            "spec_links" => [["SPEC", "§1"]],
            "task_links" => [task],
            "evidence_hashes" => ["h1"],
            "diff_refs" => [],
            "paths_tried" => ["attempt 1"],
            "risk" => "high",
            "rollback" => "r",
            "deadline" => "2024-01-02T00:00:00Z"
          }
        },
        "trace_id" => "tr",
        "span_id" => "s5",
        "actor" => "sys",
        "payload_hash" => "h4",
        "created_at" => "2024-01-01T00:04:00Z"
      }
    ]

    spans = [
      %{
        "name" => "workshop.task",
        "trace_id" => "tr",
        "span_id" => "s1",
        "parent_span_id" => nil,
        "start_time_ns" => 1_000_000_000,
        "end_time_ns" => 2_000_000_000,
        "attributes" => %{"workshop.task_id" => task},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      },
      %{
        "name" => "workshop.capability",
        "trace_id" => "tr",
        "span_id" => "s2",
        "parent_span_id" => "s1",
        "start_time_ns" => 1_100_000_000,
        "end_time_ns" => 1_500_000_000,
        "attributes" => %{"workshop.capability.name" => "x"},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      },
      %{
        "name" => "hkit.verify",
        "trace_id" => "tr",
        "span_id" => "s3",
        "parent_span_id" => "s1",
        "start_time_ns" => 1_600_000_000,
        "end_time_ns" => 1_900_000_000,
        "attributes" => %{"hkit.verdict" => "PASS"},
        "status" => :ok,
        "links" => [],
        "_dropped_count" => 0
      }
    ]

    win = %{"start" => "2024-01-01T00:00:00Z", "end" => "2024-01-01T00:05:00Z"}
    %{events: events, spans: spans, win: win, task: task}
  end

  # SPEC-H63:AC-3 — deterministic recompute, tamper detection, coverage rules
  # SPEC-H63:AC-4 — versioned dict, span_ok_rate vs task_success_rate separated

  test "recompute gives same digest and values", %{events: e, spans: s, win: w} do
    r = Projection.compute(e, s, window: w)
    assert r == Projection.compute(e, s, window: w)
    Enum.each(r, &assert(&1["source_digest"] != "" and String.length(&1["source_digest"]) == 16))
  end

  test "tampered event changes digest", %{events: e, spans: s, win: w} do
    r1 = Projection.compute(e, s, window: w)

    tampered =
      Enum.map(e, fn x ->
        if x["event_id"] == 2, do: put_in(x["payload"]["receipt_hash"], ""), else: x
      end)

    r2 = Projection.compute(tampered, s, window: w)
    m1 = Enum.find(r1, &(&1["name"] == "capability_receipt_coverage"))
    m2 = Enum.find(r2, &(&1["name"] == "capability_receipt_coverage"))
    assert m1["source_digest"] != m2["source_digest"]
  end

  test "zero coverage -> insufficient_data" do
    r =
      Projection.compute([], [],
        window: %{"start" => "2024-01-01T00:00:00Z", "end" => "2024-01-01T00:05:00Z"}
      )

    Enum.each(r, fn m -> if m["coverage"] < 0.95, do: assert(m["value"] == :insufficient_data) end)

    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == :insufficient_data
    assert Enum.find(r, &(&1["name"] == "span_ok_rate"))["value"] == 0.0
  end

  test "dict has all 10 MVP metrics with required fields" do
    req =
      ~w(lost_ack_events capability_receipt_coverage escalation_packet_completeness task_success_rate span_ok_rate trace_coverage span_completeness time_to_first_signal_p95 verified_change_rate code_mode_tokens_ratio)

    Enum.each(req, fn n ->
      m = Dictionary.get(n)
      refute is_nil(m)

      Enum.each(
        [
          :name,
          :unit,
          :numerator,
          :denominator,
          :source,
          :coverage_rule,
          :owner,
          :guardrail,
          :definition_version
        ],
        fn k -> assert Map.has_key?(m, k) end
      )

      assert m.definition_version == "1.0.0"
    end)

    assert Dictionary.get("span_ok_rate").guardrail !=
             Dictionary.get("task_success_rate").guardrail
  end

  test "fixture values: cap_receipt=0.5, esc_complete=1.0, task_success=1.0, span_ok=1.0", %{
    events: e,
    spans: s,
    win: w
  } do
    r = Projection.compute(e, s, window: w)
    assert Enum.find(r, &(&1["name"] == "capability_receipt_coverage"))["value"] == 0.5
    assert Enum.find(r, &(&1["name"] == "escalation_packet_completeness"))["value"] == 1.0
    assert Enum.find(r, &(&1["name"] == "task_success_rate"))["value"] == 1.0
    assert Enum.find(r, &(&1["name"] == "span_ok_rate"))["value"] == 1.0
  end

  test "incomplete escalation packet -> 0 completeness", %{events: e, spans: s, win: w} do
    base = Enum.at(e, 4)
    bad = put_in(base["payload"]["packet"]["spec_links"], [])
    r = Projection.compute([bad | Enum.slice(e, 0, 4)], s, window: w)
    assert Enum.find(r, &(&1["name"] == "escalation_packet_completeness"))["value"] == 0.0
  end
end
